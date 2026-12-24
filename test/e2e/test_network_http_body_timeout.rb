# frozen_string_literal: true

require "test_helper"

# E2E — a script's Net::HTTP timeouts while it still writes a request body no
# server takes, through the real Guest Binary.
class TestE2ENetworkHttpBodyTimeout < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  STALLED_POST = <<~RUBY
    http = Net::HTTP.new("%<host>s", %<port>d)
    http.%<limit>s = 0.1
    http.write_timeout = nil
    begin
      http.post("/", "x" * %<size>d)
    rescue Timeout::Error => e
      e.class.to_s
    end
  RUBY

  # A short body, and one longer than the host holds of a body nothing takes.
  SIZES = [10, 1_000_000].freeze

  # @behavior NW-295
  def test_a_long_body_to_a_connect_that_never_opens_raises_net_open_timeout
    mock = mock_resolving({ "held.test" => "93.184.216.34" })
    sandbox = mock_sandbox(mock, timeout: 10) { |net| net.endpoint "held.test", port: 80 }
    answers = mock.hold("held.test") do
      SIZES.map { |size| post_of(size, sandbox, host: "held.test", port: 80, limit: :open_timeout) }
    end

    assert_equal %w[Net::OpenTimeout Net::OpenTimeout], answers,
                 "Net::HTTP#post with open_timeout 0.1 and write_timeout nil, whose connect never opens, must " \
                 "raise Net::OpenTimeout for a megabyte body as for a 10-byte one"
  end

  # @behavior NW-295
  def test_a_long_body_to_a_server_that_reads_nothing_raises_net_read_timeout
    answers = SIZES.map do |size|
      with_idle_peer do |port, mock|
        post_of(size, http_sandbox(port, timeout: 10, network: mock), host: "127.0.0.1", port:, limit: :read_timeout)
      end
    end

    assert_equal %w[Net::ReadTimeout Net::ReadTimeout], answers,
                 "Net::HTTP#post with read_timeout 0.1 and write_timeout nil to a server that reads nothing must " \
                 "raise Net::ReadTimeout for a megabyte body as for a 10-byte one"
  end

  private

  # What a script posting +size+ bytes raises, or the timeout a post left
  # waiting ends the run with.
  def post_of(size, sandbox, **)
    sandbox.eval(format(STALLED_POST, size:, **)).value
  rescue Kobako::TimeoutError => e
    e.class.to_s
  end
end
