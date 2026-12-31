# frozen_string_literal: true

require "test_helper"

# E2E — the UDPSocket surface a script shares with CRuby, through the real
# Guest Binary against peers the test holds: the reads that share what a
# socket holds, and the calls CRuby's refuses.
class TestE2ENetworkUdpCruby < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs
  include UdpLoopback

  BOUND_SOCKETS = <<~RUBY
    tcp = TCPSocket.new("127.0.0.1", %<tcp>d, "0.0.0.0", 0)
    tcp.write("ping")
    tcp.close_write
    any = UDPSocket.new
    bound = any.bind("<any>", "0")
    again = begin; any.bind("<any>", 0); rescue Errno::EINVAL; :invalid; end
    named = begin; UDPSocket.new.bind("127.0.0.1", 0); rescue Errno::EACCES; :refused; end
    [tcp.read, bound, again, named]
  RUBY

  # @behavior NW-117
  def test_a_socket_binds_the_local_end_the_host_allows
    with_upcase_peer do |tcp, mock|
      sandbox = loopback_sandbox(tcp, network: mock)

      assert_equal ["PING", 0, :invalid, :refused], sandbox.eval(format(BOUND_SOCKETS, tcp:)).value,
                   "TCPSocket.new with local end \"0.0.0.0\" port 0 must connect and UDPSocket#bind to " \
                   "\"<any>\" port \"0\" pass, as CRuby reads each with AI_PASSIVE, a second bind raise " \
                   "Errno::EINVAL, and a bind to 127.0.0.1 raise Errno::EACCES"
    end
  end

  # Each datagram the peer answers is "hello".
  READS = <<~RUBY
    socket = UDPSocket.new
    socket.connect("127.0.0.1", %<port>d)
    3.times { socket.send("x", 0) }
    IO.select([socket])
    reads = [%<reads>s]
    reads << begin
      socket.recv(9)
    rescue IOError
      :io_error
    end
  RUBY

  READ_ANSWERS = {
    "socket.read(2)" => %w[he hello],
    "socket.readpartial(2)" => %w[he hello],
    "socket.read_nonblock(2)" => %w[he hello],
    "socket.read(7)" => %w[hellohe hello],
    "socket.getc, socket.readpartial(9)" => %w[h ello hello],
    "socket.getc, socket.read(6)" => ["h", "ellohe", :io_error]
  }.freeze

  # @behavior NW-095
  # @behavior NW-326
  def test_a_udp_read_shorter_than_its_datagram_drops_the_rest
    READ_ANSWERS.each do |reads, answers|
      with_hello_udp_peer do |port|
        assert_equal answers, udp_sandbox(port).eval(format(READS, port:, reads:)).value,
                     "a UDPSocket's #{reads} must drop what is left of the last datagram it asked for, so #recv " \
                     "answers the next, and refuse #recv only while a read begun over held bytes holds more"
      end
    end
  end

  REFUSAL_PROBES = <<~RUBY
    refused = lambda do |&call|
      call.call
      :passed
    rescue StandardError => e
      [e.class.to_s, e.message]
    end
    socket = UDPSocket.new
    [
      refused.call { UDPSocket.new(99) }.first,
      refused.call { UDPSocket.new(:INET6) }.first,
      refused.call { UDPSocket.new("PF_INET").close },
      refused.call { UDPSocket.new("FOO") },
      refused.call { UDPSocket.new(nil) }.first,
      refused.call { UDPSocket.new(Socket::AF_INET, 0) }.last,
      refused.call { socket.send("ping") }.last,
      refused.call { socket.recv }.last,
      refused.call { Socket.new(2, 1) }.first
    ]
  RUBY

  CRUBY_REFUSALS = ["Errno::EAFNOSUPPORT", "Errno::EAFNOSUPPORT", :passed,
                    ["SocketError", "unknown socket domain: FOO"], "TypeError",
                    "wrong number of arguments (given 2, expected 0..1)",
                    "wrong number of arguments (given 1, expected 2..4)",
                    "wrong number of arguments (given 0, expected 1..3)", "NoMethodError"].freeze

  # @behavior NW-098
  def test_a_udp_socket_refuses_what_crubys_refuses
    assert_equal CRUBY_REFUSALS, udp_sandbox(9).eval(REFUSAL_PROBES).value,
                 "UDPSocket.new of a family other than AF_INET by number or name must raise " \
                 "Errno::EAFNOSUPPORT, PF_INET must open, an unknown name raise SocketError and nil TypeError, " \
                 "as rsock_family_arg reads each; UDPSocket.new, " \
                 "#send, and #recv with a wrong argument count must raise ArgumentError naming CRuby's range; " \
                 "and Socket.new must raise NoMethodError"
  end

  EXCESS_SOCKETS = <<~RUBY
    sockets = []
    begin
      20.times { sockets << UDPSocket.new }
      :all_opened
    rescue SystemCallError => e
      [e.class.to_s, e.message]
    end
  RUBY

  # @behavior NW-069
  def test_a_socket_past_the_open_file_limit_raises_emfile
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, open_file_limit: 8).egress(:local) do |net|
      net.endpoint "127.0.0.1", port: 9, protocol: :udp, addresses: [:local]
    end

    assert_equal ["Errno::EMFILE", "Too many open files - socket(2) - udp"], sandbox.eval(EXCESS_SOCKETS).value,
                 "UDPSocket.new past a Sandbox's open_file_limit must raise Errno::EMFILE, as CRuby's socket(2) does"
  end
end
