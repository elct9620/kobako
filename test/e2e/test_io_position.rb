# frozen_string_literal: true

require "test_helper"

# E2E — a stream with no position of its own, a copy whose descriptor
# another closed, and the last line a stream read, through the real Guest
# Binary.
class TestE2EIoPosition < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs
  include WritableNote

  LAST_LINES = <<~'RUBY'
    File.write("/d/f", "a\nb\n")
    [File.open("/d/f"), TCPSocket.new("127.0.0.1", 8080)].map do |io|
      [io.gets, $_, io.readline, $_, io.gets, $_]
    end
  RUBY

  SEEKS_ON_A_CAPTURE = <<~RUBY
    outcome = lambda do |&call|
      call.call
    rescue StandardError => e
      e.class.to_s
    end
    [outcome.call { $stdout.seek(0) }, outcome.call { $stdout.rewind },
     outcome.call { $stdout.pos }, outcome.call { $stderr.pos = 1 }]
  RUBY

  STALE_COPY = <<~RUBY
    file = File.open("/data/note.txt")
    copy = file.dup
    file.close
    [copy.close, copy.closed?]
  RUBY

  # @behavior IO-045
  def test_a_captured_stream_has_no_position
    assert_equal ["Errno::ESPIPE"] * 4, sandbox.eval(SEEKS_ON_A_CAPTURE).value,
                 "$stdout#seek, #rewind, #pos, and $stderr#pos= must raise Errno::ESPIPE, as CRuby's do on a pipe"
  end

  # @behavior IO-088
  def test_a_line_read_off_a_file_or_a_socket_is_the_last_line_read
    two_lines = lambda { |peer|
      peer.write("a\nb\n")
      peer.close
    }
    with_peers(two_lines) do |port, mock|
      box = loopback_sandbox(port, network: mock).mount("/d", Kobako::Filesystem::Tmpfs.new, access: :read_write)

      assert_equal [["a\n", "a\n", "b\n", "b\n", nil, nil]] * 2, box.eval(LAST_LINES).value,
                   "$_ through Sandbox#eval must hold what #gets and #readline on a File or a TCPSocket just answered"
    end
  end

  # @behavior IO-046
  def test_a_copy_whose_original_closed_closes_quietly
    assert_equal [nil, true], sandbox.eval(STALE_COPY).value,
                 "IO#close on a copy of a File whose original closed must answer nil and leave the copy closed, " \
                 "as CRuby's close does"
  end
end
