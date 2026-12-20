# frozen_string_literal: true

require "test_helper"

# E2E — a script's Net::HTTP timeouts through the real Guest Binary against a
# peer the test holds, which takes the connect and never answers.
class TestE2ENetworkHttpTimeout < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  SILENT_SERVER = <<~RUBY
    http = Net::HTTP.new("127.0.0.1", %<port>d)
    defaults = [http.open_timeout, http.read_timeout, http.write_timeout]
    http.read_timeout = 0.1
    begin
      http.get("/")
    rescue Net::ReadTimeout => e
      [defaults, e.is_a?(Timeout::Error), e.is_a?(RuntimeError)]
    end
  RUBY

  # @behavior NW-068
  def test_a_request_past_its_read_timeout_raises_net_read_timeout
    with_idle_peer do |port, mock|
      sandbox = http_sandbox(port, timeout: 10, network: mock)

      assert_equal [[[60, 60, 60], true, true], ["Net::OpenTimeout", true]],
                   [sandbox.eval(format(SILENT_SERVER, port: port)).value, stalled_open],
                   "Net::HTTP#get with read_timeout 0.1 against a server that never answers must raise " \
                   "Net::ReadTimeout, a Timeout::Error and a RuntimeError, each timeout must start at 60, and " \
                   "one with open_timeout 0.1 whose connect never opens must raise Net::OpenTimeout"
    end
  end

  STALLED_BODY = <<~RUBY
    http = Net::HTTP.new("127.0.0.1", %<port>d)
    http.read_timeout = 0.1
    begin
      http.get("/").body
    rescue Net::ReadTimeout => e
      e.class.to_s
    end
  RUBY

  # A peer that sends 3 bytes of a 10-byte body, then holds the connection
  # open until the guest lets it go.
  def stall_body(peer)
    read_head(peer)
    peer.write("HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\nabc")
    peer.read
  end

  # @behavior NW-293
  def test_a_body_that_stalls_past_its_read_timeout_raises_net_read_timeout
    answer = with_peers(method(:stall_body)) do |port, mock|
      http_sandbox(port, timeout: 10, network: mock).eval(format(STALLED_BODY, port: port)).value
    end

    assert_equal "Net::ReadTimeout", answer,
                 "Net::HTTP#get with read_timeout 0.1 against a server that sends 3 of a 10-byte body and " \
                 "then stalls must raise Net::ReadTimeout, not answer the 3 bytes as a body cut short"
  end

  STALLED_OPEN = <<~RUBY
    http = Net::HTTP.new("stall.test", 80)
    http.open_timeout = 0.1
    begin
      http.get("/")
    rescue Net::OpenTimeout => e
      [e.class.to_s, e.is_a?(Timeout::Error)]
    end
  RUBY

  # What a GET with open_timeout 0.1 to a name whose lookup never returns
  # raises.
  def stalled_open
    mock = Kobako::Network::Mock.new
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, timeout: 10, network: mock)
                             .egress(:web) { |net| net.endpoint "stall.test", port: 80 }
    mock.hold("stall.test") { sandbox.eval(STALLED_OPEN).value }
  end

  NEGATIVE_READ = <<~RUBY
    http = Net::HTTP.new("127.0.0.1", %<port>d)
    http.read_timeout = -1
    begin
      http.get("/")
    rescue ArgumentError => e
      [e.class.to_s, e.message]
    end
  RUBY

  # @behavior NW-177
  def test_a_timeout_crubys_would_refuse_raises_before_the_request_leaves
    with_idle_peer do |port, mock|
      value = http_sandbox(port, network: mock).eval(format(NEGATIVE_READ, port: port)).value

      assert_equal [["ArgumentError", "time interval must not be negative"], []], [value, mock.dialed_addresses],
                   "Net::HTTP#get with a negative read_timeout must raise ArgumentError before the request reaches " \
                   "the server, where CRuby's raises only once a read waits"
    end
  end

  UNBOUNDED_REQUEST = <<~RUBY
    http = Net::HTTP.new("127.0.0.1", %<port>d)
    http.open_timeout = nil
    http.read_timeout = nil
    http.get("/")
  RUBY

  # @behavior NW-210
  def test_a_request_waiting_on_a_server_that_never_answers_ends_with_the_run
    with_idle_peer do |port, mock|
      sandbox = http_sandbox(port, timeout: 0.3, network: mock)

      assert_raises(Kobako::TimeoutError,
                    "Net::HTTP#get with no timeout of its own against a server that never answers must end at " \
                    "the Sandbox's timeout") do
        sandbox.eval(format(UNBOUNDED_REQUEST, port: port))
      end
    end
  end
end
