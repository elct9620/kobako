# frozen_string_literal: true

require "test_helper"

# E2E — a script connecting with Socket.tcp, through the real Guest Binary
# against peers the test holds: the socket it answers, the block form, a
# refusal, and a lookup's deadline.
class TestE2ENetworkSocketTcp < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  CONNECTS = <<~RUBY
    plain = Socket.tcp("127.0.0.1", %<open>d)
    socket = nil
    answered = Socket.tcp("127.0.0.1", %<open>d) do |sock|
      socket = sock
      socket.closed?
    end
    error = begin
      Socket.tcp("127.0.0.1", %<closed>d)
    rescue SystemCallError => e
      [e.class.to_s, e.message]
    end
    past = begin
      Socket.tcp("unnamed.example", %<open>d, resolv_timeout: -1)
    rescue StandardError => e
      e.class.to_s
    end
    stalled = [0.2, -1].map do |sec|
      Socket.tcp("stall.test", %<open>d, resolv_timeout: sec)
    rescue SystemCallError => e
      [e.class.to_s, e.message]
    end
    [[plain.class.to_s, plain.closed?, plain.peeraddr[1]], answered, socket.closed?, error, past, stalled]
  RUBY

  # What CRuby's Socket.tcp raises for a lookup still waiting at its
  # resolv_timeout: deadline.
  LOOKUP_TIMEOUT_ERROR = ["Errno::ETIMEDOUT", "Connection timed out - user specified timeout"].freeze

  # What CONNECTS answers in a Sandbox reaching loopback at +open_port+ and
  # +closed_port+, and `stall.test` at +open_port+, through +mock+, which
  # pairs +open_port+ alone, so a dial to +closed_port+ is refused, and holds
  # each lookup of `stall.test` until the run ends.
  def connects(mock, open_port, closed_port)
    mock.resolve("stall.test", to: "127.0.0.1")
    sandbox = loopback_sandbox(open_port, closed_port, network: mock, timeout: 10).egress(:stall) do |net|
      net.endpoint "stall.test", port: open_port, protocol: :tcp, addresses: [:local]
    end
    mock.hold("stall.test") { sandbox.eval(format(CONNECTS, open: open_port, closed: closed_port)).value }
  end

  # @behavior NW-143
  def test_a_script_connects_with_socket_tcp_as_crubys
    with_peers(nil, count: 2) do |open_port, mock|
      closed_port = other_port(open_port)
      assert_equal [["TCPSocket", false, open_port], false, true,
                    ["Errno::ECONNREFUSED", "Connection refused - connect(2) for 127.0.0.1:#{closed_port}"],
                    "Socket::ResolutionError", [LOOKUP_TIMEOUT_ERROR] * 2], connects(mock, open_port, closed_port),
                   "Socket.tcp must answer a connected TCPSocket, close the block's socket after it and answer the " \
                   "block's value, name a refused end as host:port, and read resolv_timeout: as a deadline: a " \
                   "lookup still waiting at it raises Errno::ETIMEDOUT, and a negative one is already past, so " \
                   "a lookup answered at once still answers"
    end
  end
end
