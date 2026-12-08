# frozen_string_literal: true

require "test_helper"

# E2E — how far an http endpoint's denial reaches across the entries a
# Sandbox holds, through the real Guest Binary against a peer the test holds.
class TestE2ENetworkHttpDenial < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  REQUESTS = <<~RUBY
    ["/admin", "/%%61dmin", "/status"].map do |path|
      Net::HTTP.start("127.0.0.1", %<port>d) { |http| http.get(path) }.code
    rescue Errno::EACCES
      :refused
    end
  RUBY

  # A Sandbox built with network: +mock+ holding two entries at +port+: one
  # allowing every path but /admin, the other with no rules.
  def two_entries(mock, port)
    sandbox = mock_sandbox(mock) do |net|
      net.endpoint("127.0.0.1", port: port) do |rules|
        rules.allow :any, "/**"
        rules.deny :any, "/admin"
      end
    end
    sandbox.network(:open) { |net| net.endpoint "127.0.0.1", port: port }
  end

  # @behavior NW-272
  def test_a_denial_in_one_entry_refuses_what_another_entry_allows
    answers = with_http_peer do |port, _, mock|
      two_entries(mock, port).eval(format(REQUESTS, port: port)).value
    end

    assert_equal [:refused, :refused, "201"], answers,
                 "Net::HTTP must be refused /admin, and a spelling servers may read apart, by one entry's " \
                 "denial even where another entry at that host and port has no rules, and still reach any other path"
  end
end
