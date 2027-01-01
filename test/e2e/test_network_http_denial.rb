# frozen_string_literal: true

require "test_helper"

# E2E — how the http endpoints a Sandbox holds, in one entry or several, join
# on one request, through the real Guest Binary against a peer the test holds.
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
      net.endpoint("127.0.0.1", port:) do |rules|
        rules.allow :any, "/**"
        rules.deny :any, "/admin"
      end
    end
    sandbox.egress(:open) { |net| net.endpoint "127.0.0.1", port: }
  end

  # @behavior NW-272
  def test_a_denial_in_one_entry_refuses_what_another_entry_allows
    answers = with_http_peer do |port, _, mock|
      two_entries(mock, port).eval(format(REQUESTS, port:)).value
    end

    assert_equal [:refused, :refused, "201"], answers,
                 "Net::HTTP must be refused /admin, and a spelling servers may read apart, by one entry's " \
                 "denial even where another entry at that host and port has no rules, and still reach any other path"
  end

  PRIVATE_NAME = "svc.internal"
  PRIVATE = "10.0.0.5"

  REQUEST_EACH = <<~RUBY
    [["GET", "/health"], ["POST", "/admin"]].map do |method, path|
      Net::HTTP.start(%<name>p, 80) { |http| http.send_request(method, path) }.code
    rescue Errno::EACCES
      :refused
    end
  RUBY

  # Give +net+ an endpoint leading PRIVATE_NAME to private addresses for a GET
  # of /health alone.
  def add_health_check(net)
    net.endpoint(PRIVATE_NAME, port: 80, addresses: [:private]) { |rules| rules.allow :get, "/health" }
  end

  # What the script's GET of /health and POST to /admin each answer through
  # the Sandbox the block builds on a Mock, and how many dials left.
  def requests_to_private_name(&sandbox)
    mock = mock_resolving({ PRIVATE_NAME => PRIVATE })
    answers = with_peers(->(peer) { record_request(peer, Queue.new) }, count: 2, at: [PRIVATE, 80], mock:) do
      sandbox.call(mock).eval(format(REQUEST_EACH, name: PRIVATE_NAME)).value
    end
    [answers, mock.dialed_addresses.size]
  end

  # A Sandbox through +mock+ holding the health check and an endpoint leading
  # +host+ to public addresses, in one entry.
  def health_check_in_one_entry(mock, host)
    mock_sandbox(mock) do |net|
      net.endpoint host, port: 80
      add_health_check(net)
    end
  end

  # The same endpoints in two entries.
  def health_check_in_two_entries(mock, host)
    sandbox = mock_sandbox(mock) { |net| net.endpoint host, port: 80 }
    sandbox.egress(:health) { |net| add_health_check(net) }
  end

  # @behavior NW-324
  def test_a_request_dials_only_where_an_endpoint_allowing_it_leads
    builds = %i[health_check_in_one_entry health_check_in_two_entries]
    results = [PRIVATE_NAME, "*"].product(builds).map do |host, build|
      requests_to_private_name { |mock| send(build, mock, host) }
    end

    assert_equal [[["200", :refused], 1]] * 4, results,
                 "Net::HTTP must reach a private address for the one request its endpoint allows, and be refused " \
                 "undialed for another that only an endpoint leading to public addresses allows, the two " \
                 "endpoints in one entry or in two"
  end
end
