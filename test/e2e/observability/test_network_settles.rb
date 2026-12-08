# frozen_string_literal: true

require "test_helper"

# E2E — a name lookup and a TCP connect a sampled run makes through the real
# Guest Binary, each recorded as a span that ends as soon as it settles: a
# lookup with the addresses it found or its failure, a connect once it
# connected or with the errno that refused it.
class TestObservabilityNetworkSettles < Minitest::Test
  include CallbackSpans
  include E2eGuestHelper
  include NetworkPairs

  PUBLIC = "93.184.216.34"

  LOOKUP = <<~RUBY
    begin
      Addrinfo.getaddrinfo(%<name>p, 80, nil, :STREAM).map(&:ip_address).uniq
    rescue SocketError => e
      e.class.to_s
    end
  RUBY

  CONNECT = <<~RUBY
    begin
      TCPSocket.new(%<address>p, %<port>d).close
      :connected
    rescue SystemCallError => e
      e.class.to_s
    end
  RUBY

  def lookup(sandbox, name)
    execution = sandbox.eval(format(LOOKUP, name: name))
    [execution.value, *span(execution.events, "net:name_lookup")]
  end

  def connect(sandbox, port, address: "127.0.0.1", lookup: false)
    script = format(CONNECT, address: address, port: port)
    script = "Addrinfo.getaddrinfo(\"localhost\", nil, nil, :STREAM)\n#{script}" if lookup
    execution = sandbox.eval(script)
    [execution.value, *span(execution.events, "net:connect")]
  end

  # The virtual address a guest's lookup of `localhost` hands out for the one
  # address localhost_through answers it with.
  LOCALHOST = "198.18.0.0"

  # A Sandbox whose one entry reaches `localhost` at +port+ over TCP through
  # +mock+, which answers `localhost` with the address its pairs answer.
  def localhost_through(mock, port)
    mock.resolve("localhost", to: ADDRESS)
    mock_sandbox(mock) { |net| net.endpoint "localhost", port: port, protocol: :tcp, addresses: [:local] }
  end

  # @behavior OB-060
  def test_a_guests_name_lookup_is_recorded_from_the_name_to_its_addresses
    sandbox = mock_sandbox(mock_resolving({ "app.test" => PUBLIC })) { |net| add_tcp_hosts(net, "app.test") }
    value, entry, exit = lookup(sandbox, "app.test")

    assert_equal [["198.18.0.0"], { name: "app.test" }, { addresses: [PUBLIC] }],
                 [value, entry&.payload, exit&.payload],
                 "a guest's Addrinfo.getaddrinfo on a sampled Sandbox must record a net:name_lookup span from the " \
                 "name it asked to the real addresses the resolver answered"
  end

  # @behavior OB-061
  def test_a_name_lookup_that_finds_no_address_closes_with_its_failure
    sandbox = mock_sandbox(mock_resolving({})) { |net| add_tcp_hosts(net, "missing.test") }
    value, _, exit = lookup(sandbox, "missing.test")

    assert_equal ["Socket::ResolutionError", %w[LookupError NoName]], [value, exit&.payload&.fetch(:exception, nil)],
                 "a guest's lookup of a name an endpoint names but the resolver cannot answer must close its " \
                 "net:name_lookup span with the failure as its exception"
  end

  # @behavior OB-062
  def test_a_guests_tcp_connect_is_recorded_from_its_address_until_it_connects
    with_idle_peer do |port, mock|
      value, entry, exit = connect(localhost_through(mock, port), port, address: LOCALHOST, lookup: true)

      assert_equal [:connected, { address: "#{LOCALHOST}:#{port}" }, { real_address: "#{ADDRESS}:#{port}" }],
                   [value, entry&.payload, exit&.payload],
                   "a guest's TCPSocket.new to the address its lookup of localhost handed out must record a " \
                   "net:connect span from the address it named that closes with the real address it dialed " \
                   "and no exception once it connects"
    end
  end

  # The refusal comes from the host's own loopback, so the connect settles
  # through the reactor as a real one does, on port 1, which no test can bind.
  # @behavior OB-063
  def test_a_tcp_connect_the_peer_refuses_closes_with_its_errno
    closed = 1
    value, _, exit = connect(loopback_sandbox(closed), closed)

    assert_equal ["Errno::ECONNREFUSED", %w[Errno::ECONNREFUSED ConnectionRefused]],
                 [value, exit&.payload&.fetch(:exception, nil)],
                 "a guest's TCPSocket.new to an endpoint where nothing listens must close its net:connect span " \
                 "with the errno the connect answered, Errno::ECONNREFUSED, as its exception's class"
  end
end
