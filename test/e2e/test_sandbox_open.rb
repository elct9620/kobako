# frozen_string_literal: true

require "test_helper"
require "support/sampled_subscribers"

# A Sandbox of the bundled guest, and a whole conversation with a process.
module ProcessConversation
  include E2eGuestHelper
  include Handshake

  def sandbox(**)
    Kobako::Sandbox.new(wasm_path: REAL_WASM, **)
  end

  # Open +argv+ with every stream piped, write +input+ and close the stdin,
  # and answer the stdout, the stderr, and the ProcessStatus.
  def converse(argv, input = "", target: sandbox)
    stdin, stdout, stderr, waiter = target.open(*argv)
    within("the process's output and its end") do
      offer(stdin, input)
      [stdout.read, stderr.read, waiter.value]
    end
  ensure
    [stdin, stdout, stderr].each { |io| io&.close }
  end

  # The status and the stderr class of +script+'s error once the host app
  # closed its stdout after one line.
  def ending_once_stdout_closes(script)
    _, stdout, _, waiter = sandbox(timeout: 30).open("-e", script, in: :null, err: :capture)
    status = within("the process ending once its stdout was closed") { stdout.tap(&:gets).close || waiter.value }
    [status.exitstatus, status.execution.stderr[/Errno::EPIPE/]]
  ensure
    waiter&.kill
  end

  # Write +input+ to +stdin+ and close it. A process that ends before reading
  # its stdin refuses the write, as a pipe with no reader does.
  def offer(stdin, input)
    stdin.write(input)
  rescue Errno::EPIPE
    nil
  ensure
    stdin.close
  end
end

# E2E — Sandbox#open runs the bundled guest as a process beside the caller:
# its arguments, its standard streams over host pipes, and how it ends.
class TestE2ESandboxOpen < Minitest::Test
  include ProcessConversation

  ECHO = "while (line = $stdin.gets); print line.upcase; end"

  # @behavior PS-001
  def test_a_process_reads_what_the_host_app_writes
    stdin, stdout, stderr, waiter = sandbox.open("-e", ECHO)
    line, status = within("the echoed line and the process's end") do
      stdin.puts("hello")
      [stdout.gets, waiter.tap { stdin.close }.value]
    end

    assert_equal ["HELLO\n", 0, true], [line, status.exitstatus, status.success?],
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
    filesystem = Kobako::Filesystem::Tmpfs.new("main.rb" => "print $0, ' ', $PROGRAM_NAME, ' ', ARGV.first")
    out, = converse(["/app/main.rb", "arg"], target: sandbox.mount("/app", filesystem))

    assert_equal "/app/main.rb /app/main.rb arg", out,
                 "Sandbox#open of a mounted script's path must run it, with $0 and $PROGRAM_NAME its path"
  end

  # @behavior PS-004
  def test_an_escaping_exception_ends_with_status_one
    endings = %w[ArgumentError NoMemoryError].map do |class_name|
      _, err, status = converse(["-e", "raise #{class_name}, 'boom'"])
      [status.exitstatus, err[/boom \((\w+)\)/, 1]]
    end

    assert_equal [[1, "ArgumentError"], [1, "NoMemoryError"]], endings,
                 "Sandbox#open of a script raising unrescued, a NoMemoryError of its own included, must end with " \
                 "exit status 1 and write the message and the class to the stderr, as ruby does"
  end

  # @behavior PS-024
  def test_an_escaping_exception_reaches_a_rebound_stderr
    out, err, status = converse(["-e", "$stderr = $stdout; raise ArgumentError, 'boom'"])

    assert_equal [1, true, ""], [status.exitstatus, out.include?("boom (ArgumentError)"), err],
                 "Sandbox#open of a script binding $stderr to $stdout, then raising, must end with status 1 " \
                 "and write the error to the standard output alone, as ruby writes it through a rebound $stderr"
  end

  # @behavior PS-005
  def test_a_process_naming_no_program_ends_with_status_two
    statuses = [[], ["-"]].map { |argv| converse(argv, "print 1")[2].exitstatus }

    assert_equal [2, 2], statuses,
                 "Sandbox#open of no argument, or of -, must end with exit status 2, never reading its stdin as code"
  end

  # @behavior PS-006
  def test_a_null_standard_input_reads_its_end_at_once
    stdin, stdout, _, waiter = sandbox.open("-e", "print $stdin.read.inspect", in: :null)
    out = within("the process's output and its end") { stdout.read.tap { waiter.join } }

    assert_equal [nil, '""'], [stdin, out],
                 "Sandbox#open with in: :null must hand no stdin, and the script must read its end at once"
  end

  # @behavior PS-007
  def test_a_captured_output_lands_on_the_execution
    _, stdout, _, waiter = sandbox.open("-e", "print 'kept'", in: :null, out: :capture)
    status = within("the process's end") { waiter.value }

    assert_equal [nil, "kept"], [stdout, status.execution.stdout],
                 "Sandbox#open with out: :capture must hand no stdout, and keep the output on the status's Execution"
  end

  # @behavior PS-008
  def test_a_piped_output_is_absent_from_the_execution
    _, _, status = converse(["-e", "print 'out'; warn 'err'"])

    assert_equal [nil, nil, 0], [status.execution.stdout, status.execution.stderr, status.execution.value],
                 "Sandbox#open with every stream piped must leave the Execution's stdout and stderr nil"
  end

  # @behavior PS-010
  def test_the_block_receives_the_context_before_the_process_starts
    store = Struct.new(:answer).new("filled")
    _, stdout, _, waiter = sandbox.bind("Store").open("-e", "print Store.answer", in: :null) do |ctx|
      ctx.bind("Store", store)
    end

    ending = within("the process's output and its end") { [stdout.read, waiter.value.exitstatus] }

    assert_equal ["filled", 0], ending,
                 "Sandbox#open must fill a fillable through the block's Context before the script runs"
  end

  # @behavior PS-011
  def test_a_wait_on_a_pipe_counts_as_an_io_delay
    waiting, status = waiting_and_status_of_a_stdin_reader

    assert_equal [1, true], [waiting, status.execution.usage.delays[:io][:count] >= 1],
                 "Sandbox#open of a script waiting on its stdin must count it in :waiting_runs while it waits, " \
                 "and count the wait as an :io delay"
  end

  private

  # The :waiting_runs a script reading its stdin leaves once it waits, and
  # its status once the stdin closes.
  def waiting_and_status_of_a_stdin_reader
    target = sandbox
    stdin, stdout, _, waiter = target.open("-e", "$stdin.read", err: :capture)
    wait_until_run_waits("the process neither waited on its stdin nor ended", target, waiter)
    waiting = target.stat(:waiting_runs)
    stdin.close
    [waiting, within("the process's end once its stdin closed") { waiter.value }]
  ensure
    stdout&.close
  end
end

# How a process ends once the host app raises into its waiter.
class TestE2ESandboxOpenEnded < Minitest::Test
  include ProcessConversation

  # Open a process waiting on its stdin on +target+, raise Interrupt into
  # its waiter once it waits, and answer the streams and the waiter.
  def interrupted_process(target)
    stdin, stdout, stderr, waiter = target.open("-e", "$stdin.read")
    wait_until_run_waits("the process neither waited on its stdin nor ended", target, waiter)
    waiter.raise(Interrupt)
    [stdin, stdout, stderr, waiter]
  end

  # @behavior PS-012
  def test_raising_into_the_waiter_ends_the_process
    stdin, stdout, stderr, waiter = interrupted_process(sandbox(timeout: 30))

    assert_raises(Interrupt, "raising into Sandbox#open's waiter must end the process at once with what was raised") do
      waiter.join(MAX_WAIT)
    end
  ensure
    [stdin, stdout, stderr].each { |io| io&.close }
  end

  # @behavior PS-008
  def test_a_piped_output_is_absent_from_an_ended_process_execution
    records = SampledSubscribers::KeepsRecords.new
    stdin, stdout, stderr, waiter = interrupted_process(sandbox(timeout: 30, sample_rate: 1.0, subscribers: [records]))
    assert_raises(Interrupt) { waiter.join(MAX_WAIT) }
    execution, = records.emits.first

    assert_equal [nil, nil], [execution.stdout, execution.stderr],
                 "a subscriber of a Sandbox#open the host app ended must see piped stdout and stderr nil"
  ensure
    [stdin, stdout, stderr].each { |io| io&.close }
  end
end

# A process's failure under a host app that aborts on any Thread's exception,
# set in a child of its own so no other test aborts with it.
class TestE2ESandboxOpenAborting < Minitest::Test
  include ChildProcess

  # The main Thread waits for the waiter to end, which CRuby's abort
  # interrupts, then prints that it lived and what the waiter's value raised.
  SCRIPT = <<~RUBY
    require "kobako"
    Thread.abort_on_exception = true
    stdin, _, _, waiter = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), timeout: 0.2).open("-e", "$stdin.read")
    sleep 0.01 while waiter.alive?
    print "lived, "
    begin
      waiter.value
    rescue Kobako::TimeoutError => e
      print e.class
    end
    stdin.close
  RUBY

  # @behavior PS-029
  def test_a_process_failure_raises_from_its_waiter_alone
    assert_equal "lived, Kobako::TimeoutError", run_ruby(SCRIPT),
                 "Sandbox#open past its timeout under Thread.abort_on_exception must leave the caller's Thread " \
                 "running and raise Kobako::TimeoutError from the waiter's value, as Process.detach's waiter does"
  end
end

# Sandbox#open's caps and arguments, as the guest meets them.
class TestE2ESandboxOpenBounds < Minitest::Test
  include ProcessConversation

  # @behavior PS-009
  def test_a_process_past_its_timeout_raises_from_the_waiter
    stdin, stdout, stderr, waiter = sandbox(timeout: 0.2).open("-e", "$stdin.read")

    assert_raises(Kobako::TimeoutError, "Sandbox#open waiting on a stdin never closed must raise at its timeout") do
      within("the process's end at its timeout") { waiter.value }
    end
  ensure
    [stdin, stdout, stderr].each { |io| io&.close }
  end

  # @behavior PS-030
  def test_a_process_writing_to_an_output_never_read_raises_at_its_timeout
    stdin, stdout, stderr, waiter = sandbox(timeout: 0.2).open("-e", "$stdout.write('y' * 1_000_000)", in: :null)

    assert_raises(Kobako::TimeoutError,
                  "Sandbox#open writing more than a pipe holds to a stdout never read must raise at its timeout") do
      within("the process's end at its timeout") { waiter.value }
    end
  ensure
    [stdin, stdout, stderr].each { |io| io&.close }
  end

  # @behavior PS-027
  def test_a_process_the_memory_budget_stops_raises_as_eval_does
    script = 'a = []; loop { a << ("x" * 100_000) }'
    stdin, stdout, stderr, waiter = sandbox(memory_limit: 2 << 20).open("-e", script, in: :null)

    assert_raises(Kobako::MemoryLimitError,
                  "Sandbox#open of a script allocating past its memory budget must raise from the waiter, " \
                  "as #eval of it does") do
      within("the process's end at its memory budget") { waiter.value }
    end
  ensure
    [stdin, stdout, stderr].each { |io| io&.close }
  end

  # @behavior PS-013
  def test_a_piped_output_is_not_held_to_the_output_cap
    out, _, status = converse(["-e", "print 'x' * 100"], target: sandbox(stdout_limit: 16))

    assert_equal [100, 0], [out.bytesize, status.exitstatus],
                 "Sandbox#open with a piped stdout must hand every byte past stdout_limit to the host app"
  end

  # @behavior PS-018
  def test_a_write_to_an_output_no_longer_read_raises_epipe
    loop_script = "loop { puts 'x' * 100 }"
    endings = ["begin; #{loop_script}; rescue Errno::EPIPE => e; $stderr.print e.class; end", loop_script]
              .map { |script| ending_once_stdout_closes(script) }

    assert_equal [[0, "Errno::EPIPE"], [1, "Errno::EPIPE"]], endings,
                 "Sandbox#open of a script printing to a stdout the host app closed must raise Errno::EPIPE in it, " \
                 "and one left unrescued must end with status 1 naming it, as no signal reaches the guest"
  end

  # @behavior PS-014
  def test_a_wrong_argument_ends_with_status_one
    target = sandbox.mount("/app", Kobako::Filesystem::Tmpfs.new("d/x.rb" => "", "p.rb" => "")) { |path, _| path != "/app/p.rb" }
    endings = [["-z"], ["-e"], ["/nope.rb"], ["/app/d"], ["/app/p.rb"]].map do |argv|
      _, err, status = converse(argv, target: target)
      [status.exitstatus, err[/\Akobako: (.*) \(/, 1]]
    end

    assert_equal [[1, "invalid option -z"], [1, "no code specified for -e"],
                  [1, "No such file or directory -- /nope.rb"], [1, "Is a directory -- /app/d"],
                  [1, "Permission denied -- /app/p.rb"]], endings,
                 "Sandbox#open of an unknown switch, -e with no code, a missing path, a directory, or a refused path " \
                 "must end with 1, naming the mistake on the stderr after kobako, as ruby does"
  end

  # @behavior PS-021
  def test_each_dash_e_adds_a_line_to_the_program
    out, = converse(["-e", "a = 1", "-e", "b = a + 1", "-eprint b"])

    assert_equal "2", out, "Sandbox#open of two -e switches and one joined to its code must run them as one program"
  end
end

# How a process's exit, exit!, abort, or SystemExit sets its status.
class TestE2ESandboxOpenStatus < Minitest::Test
  include ProcessConversation

  # @behavior PS-015
  def test_a_scripts_exit_ends_with_the_status_it_gives
    endings = ["exit(3)", "exit(true)", "exit(false)", "raise SystemExit", "exit(2**40)"].map do |script|
      _, err, status = converse(["-e", script])
      [status.exitstatus, err[/RangeError/] || err]
    end

    assert_equal [[3, ""], [0, ""], [1, ""], [0, ""], [1, "RangeError"]], endings,
                 "Sandbox#open of exit(3), exit(true), exit(false), an unrescued SystemExit, and exit(2**40) must " \
                 "end with 3, 0, 1, 0, and 1, writing nothing to the stderr but the last's RangeError, as ruby does"
  end

  # @behavior PS-022
  def test_a_redefined_status_leaves_the_exit_status_as_given
    endings = ["def status = 9", "def status = raise('x')"].map do |redefinition|
      _, err, status = converse(["-e", "class SystemExit; #{redefinition}; end; exit(3)"])
      [status.exitstatus, err]
    end

    assert_equal [[3, ""], [3, ""]], endings,
                 "Sandbox#open of exit(3) after SystemExit#status was redefined to answer 9 or to raise must end " \
                 "with 3 and write nothing, as ruby reads the status its exit kept"
  end

  # @behavior PS-023
  def test_an_at_status_past_an_int_ends_with_its_low_byte
    statuses = ["2**40", "2**33 + 5"].map do |held|
      _, _, status = converse(["-e", "e = SystemExit.new; e.instance_variable_set(:@status, #{held}); raise e"])
      status.exitstatus
    end

    assert_equal [0, 5], statuses,
                 "Sandbox#open of a script raising a SystemExit whose @status is 2**40 or 2**33 + 5 must end " \
                 "with its low byte, 0 and 5, as mruby casts the @status it keeps"
  end

  # @behavior PS-025
  def test_abort_writes_its_message_and_ends_with_one
    aborted = converse(["-e", "abort('bye')"]).then { |out, err, status| [out, err, status.exitstatus] }
    rescued, = converse(["-e", "begin; abort('m'); rescue SystemExit => e; p [e.status, e.message]; end"])

    assert_equal [["", "bye\n", 1], "[1, \"m\"]\n"], [aborted, rescued],
                 "Sandbox#open of abort('bye') must write bye to the stderr and end with 1, and a rescued " \
                 "abort('m') must carry status 1 and message m, as ruby's abort does"
  end

  # A script rescuing each way it may end, printing each one's status and
  # success? in turn.
  RESCUED_EXITS_SCRIPT = <<~RUBY
    seven = Object.new
    def seven.to_int = 7
    [-> { exit(3) }, -> { raise SystemExit }, -> { raise SystemExit.new(5) },
     -> { exit(seven) }, -> { raise SystemExit.new(2.5) }].each do |ending|
      ending.call
    rescue SystemExit => e
      print e.status, " ", e.success?, ";"
    end
  RUBY

  # @behavior PS-016
  def test_a_script_reads_the_status_of_an_exit_it_rescues
    out, = converse(["-e", RESCUED_EXITS_SCRIPT])

    assert_equal "3 false;0 true;5 false;7 false;2 false;", out,
                 "a script rescuing exit(3), a raised SystemExit, SystemExit.new(5), exit of an object whose " \
                 "to_int answers 7, and SystemExit.new(2.5) must read status 3, 0, 5, 7, and 2, as CRuby's " \
                 "SystemExit does"
  end

  # @behavior PS-017
  def test_a_scripts_exit_bang_ends_with_the_status_it_gives
    endings = ["exit!(0)", "exit!(4)", "exit!(false)", "exit!", "exit!(2**40)"].map do |script|
      _, err, status = converse(["-e", script])
      [status.exitstatus, status.success?, err[/RangeError/]]
    end

    assert_equal [[0, true, nil], [4, false, nil], [1, false, nil], [1, false, nil], [1, false, "RangeError"]], endings,
                 "Sandbox#open of exit!(0), exit!(4), exit!(false), exit!, and exit!(2**40) must end with " \
                 "0, 4, 1, 1, and 1, only the first a success and the last raising RangeError, as CRuby's exit! does"
  end

  # @behavior PS-019
  def test_a_status_past_one_byte_ends_with_its_low_byte
    statuses = ["exit(256)", "exit(-1)", "exit!(256)"].map { |script| converse(["-e", script])[2].exitstatus }

    assert_equal [0, 255, 0], statuses,
                 "Sandbox#open of exit(256), exit(-1), and exit!(256) must end with their low byte, as Linux keeps it"
  end

  # @behavior PS-020
  def test_an_exit_bang_status_of_126_or_more_ends_the_process_with_it
    if GuestBuild.wasip2?
      assert_equal 126, converse(["-e", "exit!(126)"])[2].exitstatus,
                   "Sandbox#open of exit!(126) must end with exit status 126, as ruby does"
    else
      assert_raises(Kobako::TrapError, "Sandbox#open of exit!(126) must raise TrapError from the waiter") do
        converse(["-e", "exit!(126)"])
      end
    end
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

  def test_an_argument_holding_a_nul_is_refused
    assert_raises(ArgumentError, "Sandbox#open must refuse an argument holding a NUL, which WASI cannot hand over") do
      Kobako::Sandbox.new(wasm_path: REAL_WASM).open("-e", "p ARGV", "a\0b")
    end
  end
end
