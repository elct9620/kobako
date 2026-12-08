# frozen_string_literal: true

require "test_helper"

# E2E — a Sandbox#network block adding to the object given beside it, through
# the real Guest Binary against a peer the test holds.
class TestE2ENetworkBuilder < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  CONNECT = <<~RUBY
    begin
      TCPSocket.new("127.0.0.1", %<port>d)
      :connected
    rescue Errno::EACCES
      :refused
    end
  RUBY

  # An entry naming one loopback TCP endpoint, whose own connect? refuses
  # every connect while +refusing+.
  RefusesWhileTold = Struct.new(:port, :refusing) do
    def endpoints
      [Kobako::Network::Endpoint.new(host: "127.0.0.1", port: port, protocol: :tcp, addresses: [:local])]
    end

    def connect?(_connection) = !refusing
  end

  # Connect through +mock+ from a sandbox given that entry and a block whose
  # connect policy answers +block_allows+.
  def connect_through(port, mock, refusing:, block_allows:)
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, network: mock)
    sandbox.network(:given, RefusesWhileTold.new(port, refusing)) { |net| net.policy(:connect) { block_allows } }
    sandbox.eval(format(CONNECT, port: port)).value
  end

  # @behavior NW-020
  def test_a_block_adds_its_policy_to_the_object_given_beside_it
    with_idle_peer do |port, mock|
      answers = [[false, true], [true, true], [false, false]].map do |refusing, block_allows|
        connect_through(port, mock, refusing: refusing, block_allows: block_allows)
      end

      assert_equal %i[connected refused refused], answers,
                   "Sandbox#network given an object and a block must reach the object's endpoints and refuse " \
                   "what either the object's connect? or the block's policy(:connect) refuses"
    end
  end
end
