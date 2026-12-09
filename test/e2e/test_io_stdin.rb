# frozen_string_literal: true

require "test_helper"

# E2E — the standard input through real mruby: what a run given no input
# reads, the IO surface descriptor 0 answers as a pipe's read end, and the
# Kernel readers over `$stdin`.
class TestE2EIoStdin < Minitest::Test
  include E2eGuestHelper
  include Handshake

  def setup
    @sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
  end

  # @behavior IO-058
  def test_standard_input_reports_descriptor_zero
    assert_equal [0, true], @sandbox.eval("[STDIN.fileno, $stdin.equal?(STDIN)]").value,
                 "STDIN.fileno through Sandbox#eval must answer 0, and $stdin must start as STDIN"
  end

  # @behavior IO-059
  def test_a_run_given_no_input_reads_its_end_at_once
    assert_equal ["", nil, true], @sandbox.eval("[STDIN.read, STDIN.gets, STDIN.eof?]").value,
                 "Sandbox#eval gives no input, so STDIN must read an empty String, then nil, and stand at its end"
  end

  # @behavior IO-060
  def test_an_io_over_descriptor_zero_reads
    assert_nil @sandbox.eval('IO.new(0, "r").gets').value,
               "IO.new(0, \"r\") through Sandbox#eval must build a reader that answers nil at the end"
  end

  # @behavior IO-061
  def test_an_io_over_descriptor_zero_refuses_to_write
    assert_equal "Errno::EINVAL",
                 @sandbox.eval('begin; IO.new(0, "w"); "built"; rescue SystemCallError => e; e.class.to_s; end').value,
                 "IO.new(0, \"w\") through Sandbox#eval must raise Errno::EINVAL, as CRuby's does over a pipe"
  end

  # @behavior IO-062
  def test_standard_input_has_no_position
    assert_equal %w[Errno::ESPIPE Errno::ESPIPE],
                 @sandbox.eval(<<~RUBY).value,
                   [-> { STDIN.pos }, -> { STDIN.seek(0) }].map do |call|
                     call.call
                     "answered"
                   rescue SystemCallError => e
                     e.class.to_s
                   end
                 RUBY
                 "STDIN.pos and STDIN.seek through Sandbox#eval must raise Errno::ESPIPE, as a pipe has no position"
  end

  # @behavior IO-063
  def test_standard_input_is_not_a_terminal
    refute @sandbox.eval("STDIN.tty?").value,
           "STDIN.tty? through Sandbox#eval must answer false"
  end

  # @behavior IO-064
  def test_a_closed_standard_input_is_no_longer_reached
    err = assert_raises(Kobako::SandboxError) { @sandbox.eval("STDIN.close; IO.new(0)") }

    assert_includes err.message, "kobako IO only supports fd",
                    "IO.new(0) after STDIN.close through Sandbox#eval must fail naming the descriptor constraint"
  end

  # @behavior IO-076
  def test_a_closed_standard_output_writes_no_more
    result = @sandbox.eval("$stdout.close; [$stdout.closed?, (begin; puts 1; rescue IOError => e; e.message; end)]")

    assert_equal [true, "closed stream"], result.value,
                 "Sandbox#eval of $stdout.close then puts must read closed and raise IOError, as CRuby's does"
  end

  # @behavior IO-069
  def test_the_kernel_readers_reach_a_rebound_stdin
    script = <<~RUBY
      source = Object.new
      def source.gets(*) = "rebound"
      $stdin = source
      [gets, $_]
    RUBY

    assert_equal %w[rebound rebound], @sandbox.eval(script).value,
                 "Kernel#gets through Sandbox#eval must read the object bound to $stdin and keep its line in $_"
  end

  # @behavior IO-070
  def test_gets_reads_the_next_line_and_keeps_it
    assert_equal '["a\n", "a\n"]', fed("a\nb\n", "print [gets, $_].inspect"),
                 "Kernel#gets through Sandbox#open must answer the first line of the input and keep it in $_"
  end

  # @behavior IO-071
  def test_a_line_read_leaves_the_rest_for_the_next_read
    assert_equal '"b\n"', fed("a\nb\n", "$stdin.gets; print $stdin.read.inspect"),
                 "$stdin.read through Sandbox#open after a line read must answer what followed that line"
  end

  # @behavior IO-072
  def test_readline_at_the_end_raises_eof_error
    assert_equal "EOFError", fed("a\n", "readline; begin; readline; rescue EOFError => e; print e.class; end"),
                 "a second Kernel#readline through Sandbox#open of one line must raise EOFError"
  end

  # @behavior IO-073
  def test_readlines_reads_every_line
    assert_equal '["a\n", "b\n"]', fed("a\nb\n", "print readlines.inspect"),
                 "Kernel#readlines through Sandbox#open must answer every line of the input in order"
  end

  # @behavior IO-074
  def test_the_end_is_seen_once_the_writer_closes
    assert_equal "true", fed("a\n", "$stdin.gets; print $stdin.eof?"),
                 "$stdin.eof? through Sandbox#open must answer true once the Host App closed its stdin"
  end

  # @behavior IO-075
  def test_select_waits_on_the_standard_input
    assert_equal "hi", fed("hi", "IO.select([STDIN]) && print(STDIN.read)", once_waiting: true),
                 "IO.select on STDIN through Sandbox#open must wait until the Host App writes, then answer it ready"
  end

  private

  # What +script+ writes, run by Sandbox#open with +input+ on its stdin;
  # +once_waiting+ holds the input until the script waits on its stdin.
  def fed(input, script, once_waiting: false)
    stdin, stdout, _, waiter = @sandbox.open("-e", script, err: :capture)
    wait_until("the process never waited on its stdin") { @sandbox.stat(:waiting_runs) == 1 } if once_waiting
    within("the process's output and its end") do
      stdin.write(input)
      stdin.close
      stdout.read.tap { waiter.join }
    end
  ensure
    [stdin, stdout].each { |io| io&.close }
  end
end
