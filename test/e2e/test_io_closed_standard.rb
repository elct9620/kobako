# frozen_string_literal: true

require "test_helper"

# E2E — what a script that closes a standard stream still reaches through
# real mruby: the descriptor stays open, as CRuby keeps 0 to 2 open.
class TestE2EIoClosedStandard < Minitest::Test
  include E2eGuestHelper
  include Handshake

  # A guest that closes its three standard streams, opens a file, wraps the
  # standard descriptors again, and raises past its end.
  CLOSED_STANDARD_SCRIPT = <<~RUBY
    [$stdin, $stdout, $stderr].each(&:close)
    file = File.open("/data/note.txt", "w")
    IO.new(1, "w").write([IO.new(0).gets, file.fileno > 2].inspect)
    IO.new(2, "w").write("err;")
    raise "boom"
  RUBY

  def setup
    @sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
                              .mount("/data", Kobako::Filesystem::Tmpfs.new, access: :read_write)
  end

  # @behavior IO-064
  def test_a_closed_standard_stream_keeps_its_descriptor
    out, err = outputs_of(CLOSED_STANDARD_SCRIPT)

    assert_equal "[nil, true]", out,
                 "after a script closes $stdin, $stdout, and $stderr through Sandbox#open, IO.new(0) and IO.new(1) " \
                 "must reach their streams and a file it opens must take none of 0 to 2, as CRuby keeps them open"
    assert_match(/\Aerr;-e:\d+: boom \(RuntimeError\)/, err,
                 "an uncaught error after $stderr.close through Sandbox#open must reach the standard error, " \
                 "never a file opened later")
  end

  # @behavior IO-079
  def test_warn_reaches_the_standard_error_after_stderr_closes
    out, err = outputs_of(<<~RUBY)
      $stderr.close
      warn "late"
      $stderr = Object.new.tap { |sink| def sink.write(*) = print("sink;") }
      warn "rebound"
      print :done
    RUBY

    assert_equal ["done", %w[late rebound]], [out, err.lines(chomp: true)],
                 "warn after $stderr.close through Sandbox#open, then after $stderr is rebound, must reach the " \
                 "standard error and go on, as CRuby writes past its closed original to descriptor 2"
  end

  private

  # What +script+ writes to its standard output and error, run by
  # Sandbox#open with its stdin closed at once.
  def outputs_of(script)
    stdin, stdout, stderr, waiter = @sandbox.open("-e", script)
    stdin.close
    within("the process's outputs and its end") { [stdout.read, stderr.read].tap { waiter.join } }
  ensure
    [stdin, stdout, stderr].each { |io| io&.close }
  end
end
