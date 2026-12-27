# frozen_string_literal: true

require "test_helper"

# E2E — an endpoint whose host is a wildcard, through the real Guest Binary:
# which ones stand, and what a guest reaches through one.
class TestE2EEgressWildcard < Minitest::Test
  include E2eGuestHelper

  def sandbox_of(host, sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM), **)
    sandbox.egress(:api) { |egress| egress.endpoint(host, **) }
  end

  # @behavior NW-029
  def test_a_wildcard_leading_to_private_addresses_raises_argument_error
    sandbox = sandbox_of("*.example.com", port: 443, addresses: [:private])

    assert_raises(ArgumentError,
                  "Sandbox#eval with a wildcard endpoint whose addresses name :private must raise ArgumentError") do
      sandbox.eval("1 + 1")
    end
  end

  # @behavior NW-316
  def test_a_wildcard_no_name_could_match_raises_argument_error
    sandbox = sandbox_of("api.*.com", port: 443)

    assert_raises(ArgumentError,
                  "Sandbox#eval with an endpoint host of \"api.*.com\" must raise ArgumentError, as no name " \
                  "could match it") { sandbox.eval("1 + 1") }
  end

  # A network where one name leads to a public address answering at +server+,
  # and another leads inside.
  def network_reaching(server)
    Kobako::Network::Mock.new.tap do |mock|
      mock.resolve("public.example", to: "93.184.216.34")
      mock.resolve("inside.example", to: "10.0.0.1")
      mock.route("93.184.216.34", 80, to: ["127.0.0.1", server.addr[1]])
    end
  end

  CONNECTS_TO_EACH = <<~RUBY
    ["public.example", "inside.example", "93.184.216.34"].map do |host|
      TCPSocket.new(host, 80).close
      "connected"
    rescue SystemCallError => e
      e.class.to_s
    end
  RUBY

  # @behavior NW-315
  def test_an_endpoint_of_every_name_reaches_public_names_alone
    TCPServer.open("127.0.0.1", 0) do |server|
      sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, network: network_reaching(server))
      sandbox_of("*", sandbox, port: 80, protocol: :tcp)

      assert_equal %w[connected Errno::EACCES Errno::EACCES], sandbox.eval(CONNECTS_TO_EACH).value,
                   "TCPSocket.new under an endpoint of host \"*\" must reach a name leading to a public address, " \
                   "and raise Errno::EACCES for a name leading inside and for a literal address"
    end
  end
end
