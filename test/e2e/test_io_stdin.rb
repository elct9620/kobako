# frozen_string_literal: true

require "test_helper"

# E2E — the standard input through real mruby: what a run given no input
# reads, the IO surface descriptor 0 answers as a pipe's read end, and the
# Kernel readers over `$stdin`.
class TestE2EIoStdin < Minitest::Test
  include E2eGuestHelper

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
end
