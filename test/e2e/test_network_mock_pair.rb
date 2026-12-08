# frozen_string_literal: true

require "test_helper"

# E2E — a guest's dials a Mock answers with a pair: the test holds one end as
# a TCPSocket and answers through it as a server would, with no listener.
class TestE2ENetworkMockPair < Minitest::Test
  include E2eGuestHelper
  include NetworkLoopback
  include TlsLoopback

  PAIRED = "93.184.216.34"
  ROUTED = "93.184.216.35"
  REFUSED = "93.184.216.36"

  # Each host's TCPSocket writing "ping" and answering what it read back, or
  # the class of what the connect raised.
  CONNECT_EACH = <<~RUBY
    %<hosts>p.map do |host|
      socket = TCPSocket.new(host, 80)
      socket.write("ping")
      socket.close_write
      socket.read
    rescue => e
      e.class.to_s
    end
  RUBY

  HOSTS = %w[paired.test paired.test paired.test routed.test refused.test].freeze

  # A Mock pairing PAIRED twice, routing ROUTED to the loopback +port+, and
  # refusing REFUSED, with the test's ends answering each write's upcase and
  # the pair's place in order.
  def paired_twice(port)
    mock = mock_resolving({ "paired.test" => PAIRED, "routed.test" => ROUTED, "refused.test" => REFUSED })
    answering = Array.new(2) { |index| upcase_through(mock.pair(PAIRED, 80), index) }
    mock.route(ROUTED, 80, to: ["127.0.0.1", port])
    mock.refuse(REFUSED, 80, Errno::EHOSTUNREACH)
    [mock, answering]
  end

  # Answer what +peer+ reads until the guest's end closes its writing, with
  # its upcase and a +mark+ naming which end answered.
  def upcase_through(peer, mark)
    Thread.new do
      peer.write("#{peer.read.upcase} #{mark}")
      peer.close
    end
  end

  # What the guest's TCPSocket to each of HOSTS read through +mock+, once the
  # +answering+ ends are done.
  def connect_each(mock, answering)
    sandbox = mock_sandbox(mock) { |net| add_tcp_hosts(net, *HOSTS.uniq) }
    sandbox.eval(format(CONNECT_EACH, hosts: HOSTS)).value.tap do
      answering.each { |thread| thread.join(5) }
    end
  end

  # @behavior NW-267
  def test_a_pair_answers_a_dial_ahead_of_routes_and_refusals
    with_upcase_server do |port|
      mock, answering = paired_twice(port)
      answers = connect_each(mock, answering)

      assert_equal [["PING 0", "PING 1", "Errno::ECONNREFUSED", "PING", "Errno::EHOSTUNREACH"],
                    ([[PAIRED, 80]] * 3) + [[ROUTED, 80], [REFUSED, 80]]],
                   [answers, mock.dialed_addresses],
                   "each dial to a paired address must take the next pair in order, the test's end reading " \
                   "and answering it, and once the pairs are taken it must be refused, while a routed or " \
                   "refused address answers as it did; the Mock must read back every dial"
    end
  end

  REQUESTS = <<~RUBY
    [
      Net::HTTP.get(URI("http://%<name>s/plain")),
      Net::HTTP.start(%<name>p, 443, use_ssl: true) { |http| http.get("/secure").body }
    ]
  RUBY

  # Read one request from +peer+, hand back its request line, and answer it
  # with +body+.
  def serve_once(peer, body)
    line = peer.gets("\r\n\r\n").lines.first.chomp
    peer.write("HTTP/1.1 200 OK\r\ncontent-length: #{body.bytesize}\r\nconnection: close\r\n\r\n#{body}")
    peer.close
    line
  end

  # A Mock trusting a test's CA, paired at SERVER_NAME's ports 80 and 443,
  # with the test serving the first in clear and the second over TLS.
  def paired_for_http
    ca, cert, key = issued_by_a_ca
    mock = mock_resolving({ SERVER_NAME => PAIRED }, trusted_ca: ca.to_pem)
    plain = mock.pair(PAIRED, 80)
    secure = mock.pair(PAIRED, 443)
    serving = [Thread.new { serve_once(plain, "plain") },
               Thread.new { serve_once(tls_server_end(secure, cert, key), "secure") }]
    [mock, serving]
  end

  # +peer+ as the TLS server's end, presenting +cert+ over +key+.
  def tls_server_end(peer, cert, key)
    OpenSSL::SSL::SSLSocket.new(peer, tls_context(cert, key)).tap do |ssl|
      ssl.sync_close = true
      ssl.accept
    end
  end

  # @behavior NW-268
  def test_a_request_over_a_pair_reaches_the_test_end
    mock, serving = paired_for_http
    sandbox = mock_sandbox(mock) do |net|
      net.endpoint SERVER_NAME, port: 80
      net.endpoint SERVER_NAME, port: 443
    end

    assert_equal [%w[plain secure], ["GET /plain HTTP/1.1", "GET /secure HTTP/1.1"]],
                 [sandbox.eval(format(REQUESTS, name: SERVER_NAME)).value, serving.map { |t| t.join(5)&.value }],
                 "an HTTP and an HTTPS request over a Mock's pairs must reach the test's ends, which read " \
                 "each request and answer it, the HTTPS one ending TLS with a certificate the trusted CA issued"
  end
end
