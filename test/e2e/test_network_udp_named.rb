# frozen_string_literal: true

require "test_helper"
require "socket"

# E2E — a script's UDPSocket connected to an endpoint's name, through the real
# Guest Binary against a loopback peer: a send naming that peer again reaches
# it, and one naming another address is refused.
class TestE2ENetworkUdpNamed < Minitest::Test
  include E2eGuestHelper
  include NetworkSandboxes

  PEER_ADDRESSES = <<~RUBY
    outcome = lambda do |&call|
      call.call
    rescue StandardError => e
      e.class.to_s
    end
    socket = UDPSocket.new
    socket.connect("localhost", %<port>d)
    virtual = socket.remote_address.ip_address
    [
      outcome.call { socket.send("a", 0, "localhost", %<port>d) },
      outcome.call { socket.send("b", 0, "LOCALHOST.", %<port>d) },
      outcome.call { socket.send("c", 0, virtual, %<port>d) },
      outcome.call { socket.send("x", 0, "localhost", %<port>d + 1) },
      outcome.call { socket.send("x", 0, "localhost..", %<port>d) },
      outcome.call { socket.send("x", 0, "unnamed.example", %<port>d) },
      outcome.call { socket.send("x", 0, "::1", %<port>d) },
      outcome.call { UDPSocket.new.tap(&:close).send("x", 0, "unnamed.example", %<port>d) },
      outcome.call { UDPSocket.new.tap(&:close).connect("unnamed.example", %<port>d) },
      outcome.call { UDPSocket.new.tap(&:close).bind("unnamed.example", 0) }
    ]
  RUBY

  ADDRESSED_OUTCOMES = [1, 1, 1, "Errno::EACCES", "Socket::ResolutionError", "Socket::ResolutionError",
                        "Errno::EAFNOSUPPORT", "IOError", "IOError", "IOError"].freeze

  # @behavior NW-168
  def test_a_connected_udp_socket_sends_to_the_peer_it_names_again
    peers = loopback_peers
    port = peers.first.addr[1]
    value = localhost_sandbox(port, protocol: :udp).eval(format(PEER_ADDRESSES, port: port)).value

    assert_equal [ADDRESSED_OUTCOMES, %w[a b c]], [value, receive_from_any(peers, 3).sort],
                 "UDPSocket#send naming the host #connect named in any case, or the peer's address, at its port " \
                 "must reach that peer; one to another port must raise Errno::EACCES, and one to a name the " \
                 "resolver refuses, a name no endpoint allows, or IPv6 must raise what a connect to it would, " \
                 "while a closed socket's send, connect, and bind raise IOError before any lookup"
  ensure
    peers&.each(&:close)
  end

  # Peers on IPv4 loopback and, where the host has one, IPv6 loopback at the
  # same port, since localhost may lead to either first. Another test may hold
  # the IPv6 port the IPv4 one leaves free, so a port taken that way gives way
  # to the next.
  def loopback_peers
    64.times do
      v4 = UDPSocket.new.tap { |peer| peer.bind("127.0.0.1", 0) }
      return [v4, ipv6_peer(v4.addr[1])].compact
    rescue Errno::EADDRINUSE
      v4.close
    end
    flunk "no port among 64 was free over both IPv4 and IPv6 loopback"
  end

  # A peer on IPv6 loopback at +port+, or nil where the host has none.
  def ipv6_peer(port)
    peer = UDPSocket.new(Socket::AF_INET6)
    peer.bind("::1", port)
    peer
  rescue Errno::EADDRNOTAVAIL, Errno::EAFNOSUPPORT
    peer&.close
    nil
  rescue Errno::EADDRINUSE
    peer.close
    raise
  end

  # Up to +count+ datagrams any of +peers+ receives, each within a few seconds.
  def receive_from_any(peers, count)
    Array.new(count).filter_map do
      readable, = IO.select(peers, nil, nil, 5)
      readable&.first&.recv(16)
    end
  end
end
