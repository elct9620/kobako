# frozen_string_literal: true

require "test_helper"

# A Sandbox of the bundled guest, and a whole conversation with a process.
module ProcessConversation
  include E2eGuestHelper

  def sandbox(**)
    Kobako::Sandbox.new(wasm_path: REAL_WASM, **)
  end

  # Open +argv+ with every stream piped, write +input+ and close the stdin,
  # and answer the stdout, the stderr, and the ProcessStatus. A process that
  # ends before reading its stdin refuses the write, as a pipe with no reader
  # does.
  def converse(argv, input = "", target: sandbox)
    stdin, stdout, stderr, waiter = target.open(*argv)
    begin
      stdin.write(input)
    rescue Errno::EPIPE
      nil
    end
    stdin.close
    [stdout.read, stderr.read, waiter.value]
  ensure
    [stdout, stderr].each { |io| io&.close }
  end
end

# E2E — Sandbox#open runs the bundled guest as a process beside the caller:
# its arguments, its standard streams over host pipes, and how it ends.
class TestE2ESandboxOpen < Minitest::Test
  include ProcessConversation
  include Handshake

  ECHO = "while (line = $stdin.gets); print line.upcase; end"

  # @behavior PS-001
  def test_a_process_reads_what_the_host_app_writes
    stdin, stdout, stderr, waiter = sandbox.open("-e", ECHO)
    stdin.puts("hello")
    line = stdout.gets
    stdin.close

    assert_equal ["HELLO\n", 0, true], [line, waiter.value.exitstatus, waiter.value.success?],
                 "Sandbox#open of a script echoing its stdin must hand each line back while it runs, then end with 0"
  ensure
    [stdin, stdout, stderr].each { |io| io&.close }
  end

  # @behavior PS-002
  def test_the_words_after_the_program_reach_argv
    out, = converse(["-e", "print ARGV.inspect, ' ', $0", "one", "--", "two"])

    assert_equal '["one", "--", "two"] -e', out,
                 "Sandbox#open must hand the script every word after -e's code in ARGV, as ruby does, with $0 \"-e\""
  end

  # @behavior PS-003
  def test_a_program_named_by_its_path_runs_from_a_mount
    filesystem = Kobako::Filesystem::Tmpfs.new("main.rb" => "print $0, ' ', ARGV.first")
    out, = converse(["/app/main.rb", "arg"], target: sandbox.mount("/app", filesystem))

    assert_equal "/app/main.rb arg", out,
                 "Sandbox#open of a mounted script's path must run it, with $0 its path"
  end

  # @behavior PS-004
  def test_an_escaping_exception_ends_with_status_one
    _, err, status = converse(["-e", "raise ArgumentError, 'boom'"])

    assert_equal 1, status.exitstatus, "Sandbox#open of a script raising unrescued must end with exit status 1"
    assert_match(/boom \(ArgumentError\)/, err, "the stderr must carry the message and the class, as ruby's does")
  end

  # @behavior PS-005
  def test_a_process_naming_no_program_ends_with_status_two
    _, _, status = converse([], "print 1")

    assert_equal 2, status.exitstatus,
                 "Sandbox#open of no argument must end with exit status 2, never reading its stdin as the program"
  end

  # @behavior PS-006
  def test_a_null_standard_input_reads_its_end_at_once
    stdin, stdout, _, waiter = sandbox.open("-e", "print $stdin.read.inspect", in: :null)

    assert_equal [nil, '""'], [stdin, stdout.read],
                 "Sandbox#open with in: :null must hand no stdin, and the script must read its end at once"
    waiter.join
  end

  # @behavior PS-007
  def test_a_captured_output_lands_on_the_execution
    _, stdout, _, waiter = sandbox.open("-e", "print 'kept'", in: :null, out: :capture)

    assert_equal [nil, "kept"], [stdout, waiter.value.execution.stdout],
                 "Sandbox#open with out: :capture must hand no stdout, and keep the output on the status's Execution"
  end

  # @behavior PS-008
  def test_a_piped_output_is_absent_from_the_execution
    _, _, status = converse(["-e", "print 'out'; warn 'err'"])

    assert_equal [nil, nil, 0], [status.execution.stdout, status.execution.stderr, status.execution.value],
                 "Sandbox#open with every stream piped must leave the Execution's stdout and stderr nil"
  end

  # @behavior PS-009
  def test_a_process_past_its_timeout_raises_from_the_waiter
    stdin, stdout, stderr, waiter = sandbox(timeout: 0.2).open("-e", "$stdin.read")

    assert_raises(Kobako::TimeoutError, "Sandbox#open waiting on a stdin never closed must raise at its timeout") do
      waiter.value
    end
  ensure
    [stdin, stdout, stderr].each { |io| io&.close }
  end

  # @behavior PS-010
  def test_the_block_receives_the_context_before_the_process_starts
    store = Struct.new(:answer).new("filled")
    _, stdout, _, waiter = sandbox.bind("Store").open("-e", "print Store.answer", in: :null) do |ctx|
      ctx.bind("Store", store)
    end

    assert_equal ["filled", 0], [stdout.read, waiter.value.exitstatus],
                 "Sandbox#open must fill a fillable through the block's Context before the script runs"
  end

  # @behavior PS-011
  def test_a_wait_on_a_pipe_counts_as_an_io_delay
    target = sandbox
    stdin, stdout, _, waiter = target.open("-e", "$stdin.read", err: :capture)
    wait_until("the process never waited on its stdin") { target.stat(:waiting_runs) == 1 }
    stdin.close

    assert_operator waiter.value.execution.usage.delays[:io][:count], :>=, 1,
                    "Sandbox#open of a script waiting on its stdin must count the wait as an :io delay"
  ensure
    stdout&.close
  end

  # @behavior PS-012
  def test_raising_into_the_waiter_ends_the_process
    target = sandbox(timeout: 30)
    stdin, stdout, stderr, waiter = target.open("-e", "$stdin.read")
    wait_until("the process never waited on its stdin") { target.stat(:waiting_runs) == 1 }
    waiter.raise(Interrupt)

    assert_raises(Interrupt, "raising into Sandbox#open's waiter must end the process at once with what was raised") do
      waiter.join(MAX_WAIT)
    end
  ensure
    [stdin, stdout, stderr].each { |io| io&.close }
  end
end

# Sandbox#open's caps and arguments, as the guest meets them.
class TestE2ESandboxOpenBounds < Minitest::Test
  include E2eGuestHelper

  # @behavior PS-013
  def test_a_piped_output_is_not_held_to_the_output_cap
    _, stdout, _, waiter = Kobako::Sandbox.new(wasm_path: REAL_WASM, stdout_limit: 16)
                                          .open("-e", "print 'x' * 100", in: :null)

    assert_equal [100, 0], [stdout.read.bytesize, waiter.value.exitstatus],
                 "Sandbox#open with a piped stdout must hand every byte past stdout_limit to the Host App"
  end

  # @behavior PS-014
  def test_a_wrong_argument_ends_with_status_one
    endings = [["-z"], ["-e"], ["/nope.rb"]].map do |argv|
      _, stdout, stderr, waiter = Kobako::Sandbox.new(wasm_path: REAL_WASM).open(*argv, in: :null)
      stdout.read
      [waiter.value.exitstatus, stderr.read.empty?]
    end

    assert_equal [[1, false]] * 3, endings,
                 "Sandbox#open of an unknown switch, -e with no code, or a missing path must end with 1, " \
                 "naming the mistake on the stderr"
  end
end

# Sandbox#open refuses what it cannot hand the guest, before any run starts.
class TestE2ESandboxOpenRefusals < Minitest::Test
  include E2eGuestHelper

  def test_a_stream_given_another_value_is_refused
    assert_raises(ArgumentError, "Sandbox#open must refuse in: given neither :pipe nor :null") do
      Kobako::Sandbox.new(wasm_path: REAL_WASM).open("-e", "1", in: :capture)
    end
  end

  def test_an_argument_that_is_no_string_is_refused
    assert_raises(TypeError, "Sandbox#open must refuse an argument that is not a String") do
      Kobako::Sandbox.new(wasm_path: REAL_WASM).open("-e", 1)
    end
  end
end
