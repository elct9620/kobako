# frozen_string_literal: true

require "test_helper"

# E2E — what a script's names answer and where its connects lead, staged
# through a Kobako::Network::Mock beneath the same rules as the host's own.
class TestE2ENetworkMockNames < Minitest::Test
  include E2eGuestHelper
  include NetworkSandboxes

  PUBLIC = "93.184.216.34"

  CONNECT_EACH = <<~RUBY
    %<hosts>p.map do |host|
      socket = TCPSocket.new(host, 80)
      socket.write("ping")
      socket.close_write
      peer = socket.peeraddr[3]
      [socket.read, peer]
    rescue => e
      e.class.to_s
    end
  RUBY

  def connect_each(sandbox, *hosts)
    sandbox.eval(format(CONNECT_EACH, hosts:)).value
  end

  # A Sandbox reaching `public.test` and `local.test` at the public
  # addresses alone, and `cache.test` at local ones.
  def public_and_local_sandbox(mock)
    mock_sandbox(mock) do |net|
      add_tcp_hosts(net, "public.test", "local.test")
      net.endpoint "cache.test", port: 80, protocol: :tcp, addresses: [:local]
    end
  end

  PUBLIC_V6 = "2606:2800:220:1:248:1893:25c8:1946"

  # @behavior NW-025
  def test_a_name_whose_real_address_is_ipv6_connects_through_a_virtual_ipv4_one
    mock = mock_resolving({ "v6.test" => PUBLIC_V6 })
    server = upcase_through(mock.pair(PUBLIC_V6, 80))
    sandbox = mock_sandbox(mock) { |net| add_tcp_hosts(net, "v6.test") }

    assert_equal [[%w[PING 198.18.0.0]], [[PUBLIC_V6, 80]]],
                 [connect_each(sandbox, "v6.test"), mock.dialed_addresses],
                 "a connect to a name whose only real address is IPv6 must reach it through a virtual IPv4 " \
                 "address, as the guest has no IPv6, and dial that IPv6 address"
    server.join(5) or flunk "the peer paired at #{PUBLIC_V6} never finished answering within 5 seconds"
  end

  # Answer what +peer+ reads until the guest's end closes its writing with
  # its upcase, on a Thread of its own.
  def upcase_through(peer)
    Thread.new do
      peer.write(peer.read.upcase)
      peer.close
    end
  end

  # @behavior NW-026
  def test_a_virtual_address_no_lookup_handed_out_is_refused
    mock = mock_resolving({ "app.test" => PUBLIC })
    sandbox = mock_sandbox(mock) { |net| add_tcp_hosts(net, "app.test") }

    assert_equal [["Errno::EACCES"], []], [connect_each(sandbox, "198.18.0.7"), mock.dialed_addresses],
                 "TCPSocket to a virtual address no lookup handed out must raise Errno::EACCES and dial nothing"
  end

  # @behavior NW-028
  def test_the_hosts_own_address_is_local
    mock = mock_resolving({ "own.test" => PUBLIC }, interface_addrs: [PUBLIC])
    sandbox = mock_sandbox(mock) { |net| add_tcp_hosts(net, "own.test") }

    assert_equal [["Errno::EACCES"], []], [connect_each(sandbox, "own.test"), mock.dialed_addresses],
                 "a name resolving to one of the host's own addresses must be refused by an endpoint leading only " \
                 "to public addresses, whatever registry classes the address, and dial nothing"
  end

  # @behavior NW-215
  def test_a_mock_reads_a_name_as_a_guests_lookup_reads_it
    mock = mock_resolving({ "Bücher.Example." => PUBLIC, "CAPS.test" => PUBLIC })
    sandbox = mock_sandbox(mock) { |net| add_tcp_hosts(net, "bücher.example", "caps.test") }
    script = "%w[bücher.example caps.test.].map { |name| Addrinfo.getaddrinfo(name, 80)[0].ip_address }"
    value = sandbox.eval(script).value

    assert_equal [%w[198.18.0.0 198.18.0.1], %w[xn--bcher-kva.example caps.test]], [value, mock.lookups],
                 "Mock#resolve of an IDN with its root's dot, or of a name in capitals, must answer the guest's " \
                 "lookup of the same name in any spelling"
  end

  # @behavior NW-215
  def test_a_mock_refuses_a_host_no_lookup_asks
    mock = Kobako::Network::Mock.new
    errors = ["93.184.216.34", "empty.test..", ""].map do |host|
      assert_raises(ArgumentError) { mock.resolve(host, to: PUBLIC) }.class
    end

    assert_equal [ArgumentError] * 3, errors,
                 "Mock#resolve of an address, a name ending in an empty label, or an empty host must raise " \
                 "ArgumentError"
  end

  # @behavior NW-215
  def test_a_mock_refuses_to_hold_a_host_no_lookup_asks
    assert_raises(ArgumentError, "Mock#hold of an address must raise ArgumentError before its block runs") do
      Kobako::Network::Mock.new.hold("93.184.216.34") { flunk "a hold of an address must not run its block" }
    end
  end

  LOOKUP_ACROSS_COMPACTION = <<~RUBY
    Host::Compact.call
    Addrinfo.getaddrinfo("app.test", 80).first.ip_address
  RUBY

  # Compaction moves every movable object, so a policy the ext reached
  # through a stale address would answer as some other object.
  def test_resolve_policies_answer_after_the_host_compacts_its_heap
    skip "GC compaction unavailable on this Ruby build" unless GC.respond_to?(:verify_compaction_references)

    sandbox = mock_sandbox(mock_resolving({ "app.test" => PUBLIC })) do |net|
      add_tcp_hosts(net, "app.test")
      net.policy(:resolve) { |name| name == "app.test" }
    end
    sandbox.egress(:audit, Class.new { def resolve?(name) = name == "app.test" }.new)
    sandbox.bind("Host::Compact", -> { GC.verify_compaction_references(expand_heap: true, toward: :empty) && nil })

    assert_equal "198.18.0.0", sandbox.eval(LOOKUP_ACROSS_COMPACTION).value,
                 "a net.policy(:resolve) block and an entry's resolve? must still allow a lookup after the host " \
                 "compacts its heap mid-run"
  end
end
