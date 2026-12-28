# frozen_string_literal: true

require "test_helper"

# E2E — how much a script's socket takes and sends for the length it is asked,
# through the real Guest Binary: a short read beside a receive past the
# buffer, sends and reads of nothing, and a flush. Each literal is what CRuby
# 4.0 on Linux answers for the same calls.
class TestE2ENetworkSocketLengths < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  SHORT_READS = ["readpartial(2)", "read_nonblock(2)", "read(2)"].freeze

  TCP_MIX = <<~RUBY
    socket = TCPSocket.new("127.0.0.1", %<port>d)
    socket.write("\\r\\n")
    IO.select([socket])
    [socket.%<read>s, socket.recv(2), socket.%<read>s, socket.sysread(1)]
  RUBY

  # @behavior NW-326
  def test_a_read_of_a_length_leaves_the_rest_to_a_receive
    SHORT_READS.each do |read|
      with_answering_peers("abcdefg") do |port, mock|
        value = loopback_sandbox(port, network: mock).eval(format(TCP_MIX, port:, read:)).value

        assert_equal %w[ab cd ef g], value,
                     "TCPSocket##{read} must take two bytes only, so #recv and #sysread answer the ones after"
      end
    end
  end

  FLUSHES = <<~RUBY
    sockets = [TCPSocket.new("127.0.0.1", %<port>d), UDPSocket.new]
    open = sockets.map { |socket| [socket.flush.equal?(socket), socket.tty?, socket.isatty] }
    sockets.each(&:close)
    closed = sockets.product([:flush, :tty?, :isatty]).map do |socket, name|
      socket.public_send(name)
    rescue IOError => e
      e.message
    end
    [open, closed]
  RUBY

  # @behavior NW-327
  def test_a_socket_flushes_and_is_no_terminal
    with_idle_peer do |port, mock|
      value = loopback_sandbox(port, network: mock).eval(format(FLUSHES, port:)).value

      assert_equal [[[true, false, false]] * 2, ["closed stream"] * 6], value,
                   "#flush on an open TCPSocket and UDPSocket must answer the socket and #tty? false, and each " \
                   "must raise IOError once closed"
    end
  end

  EMPTY_SENDS = <<~RUBY
    socket = TCPSocket.new("127.0.0.1", %<port>d)
    before = [socket.send("", 0), socket.syswrite(""), socket.write_nonblock(""), socket.write("")]
    socket.shutdown(:WR)
    after = [[:send, "", 0], [:syswrite, ""], [:write_nonblock, ""], [:write, ""]].map do |call|
      socket.public_send(*call)
    rescue SystemCallError => e
      e.class.to_s
    end
    [before, after]
  RUBY

  # @behavior NW-328
  def test_an_empty_send_after_the_writing_side_shut_is_a_broken_pipe
    with_idle_peer do |port, mock|
      value = loopback_sandbox(port, network: mock).eval(format(EMPTY_SENDS, port:)).value

      assert_equal [[0] * 4, (["Errno::EPIPE"] * 3) + [0]], value,
                   "#send, #syswrite and #write_nonblock of \"\" must answer 0 on an open socket and raise " \
                   "Errno::EPIPE once #shutdown shut its writing side, where #write answers 0"
    end
  end

  SYSREAD_END = <<~RUBY
    socket = TCPSocket.new("127.0.0.1", %<port>d)
    socket.write("\\r\\n")
    socket.read
    buffer = "kept"
    begin
      socket.sysread(3, buffer)
    rescue EOFError
      [:ended, buffer]
    end
  RUBY

  # @behavior NW-329
  def test_a_sysread_at_the_end_empties_its_buffer
    with_answering_peers("abc") do |port, mock|
      assert_equal [:ended, ""], loopback_sandbox(port, network: mock).eval(format(SYSREAD_END, port:)).value,
                   "TCPSocket#sysread at the end must raise EOFError and leave its buffer empty"
    end
  end
end
