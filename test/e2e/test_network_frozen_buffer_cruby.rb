# frozen_string_literal: true

require "test_helper"

# E2E — a socket's receives given a frozen buffer, as CRuby's refuse one
# before they take a byte: a datagram or a stream's bytes taken into a buffer
# that cannot hold them would be gone.
class TestE2ENetworkFrozenBufferCruby < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs
  include UdpLoopback

  OUTCOME = <<~RUBY
    outcome = lambda do |&call|
      call.call
    rescue StandardError => e
      e.class.to_s
    end
    full = "full".freeze
  RUBY

  STREAM = <<~RUBY
    socket = TCPSocket.new("127.0.0.1", %<port>d)
    socket.write("\\r\\n")
    socket.wait_readable
    refused = [
      outcome.call { socket.read(1, full) }, outcome.call { socket.readpartial(1, full) },
      outcome.call { socket.read_nonblock(1, full) }, outcome.call { socket.sysread(1, full) },
      outcome.call { socket.recv(1, 0, full) }, outcome.call { socket.recv_nonblock(1, 0, full) }
    ]
    [refused.uniq, socket.read]
  RUBY

  # @behavior NW-309
  def test_a_frozen_buffer_takes_nothing_from_a_stream
    with_answering_peers("abcdef") do |port, mock|
      value = loopback_sandbox(port, network: mock).eval(OUTCOME + format(STREAM, port:)).value

      assert_equal [%w[FrozenError], "abcdef"], value,
                   "each receive of a TCPSocket given a frozen buffer must raise FrozenError, and a read after " \
                   "them must answer every byte the peer sent"
    end
  end

  DATAGRAM = <<~RUBY
    socket = UDPSocket.new
    socket.connect("127.0.0.1", %<port>d)
    socket.write("any")
    socket.wait_readable
    [outcome.call { socket.recv(5, 0, full) }, outcome.call { socket.recvfrom_nonblock(5, 0, full) }, socket.recv(5)]
  RUBY

  # @behavior NW-309
  def test_a_frozen_buffer_takes_no_datagram
    with_hello_udp_peer do |port|
      assert_equal %w[FrozenError FrozenError hello], udp_sandbox(port).eval(OUTCOME + format(DATAGRAM, port:)).value,
                   "each receive of a UDPSocket given a frozen buffer must raise FrozenError, and a receive after " \
                   "them must answer the datagram the peer sent"
    end
  end
end
