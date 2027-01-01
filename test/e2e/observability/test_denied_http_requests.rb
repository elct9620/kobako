# frozen_string_literal: true

require "test_helper"

# E2E — an HTTP request the egress rules refuse a guest running in the real
# Guest Binary, recorded as one net:deny_access instant telling apart the
# refusals the guest reads as one error.
class TestObservabilityDeniedHttpRequests < Minitest::Test
  include DeniedAccess
  include E2eGuestHelper
  include Handshake
  include NetworkSandboxes

  # A sampled Sandbox whose api.test, resolving to +addresses+, allows a GET
  # beneath /v1 but for the one path it denies.
  def http_ruled_sandbox(*addresses, mock: mock_resolving({ "api.test" => addresses }))
    mock_sandbox(mock, sample_rate: 1.0) do |net|
      net.endpoint("api.test", port: 80) do |rules|
        rules.allow "GET", "/v1/**"
        rules.deny "GET", "/v1/secret"
      end
    end
  end

  # What the guest read of a GET of +url+ in +sandbox+, and what each refusal
  # says was refused and why.
  def http_denials(sandbox, url)
    value, instants = denials(sandbox, "Net::HTTP.get(URI(#{url.dump}))")
    [value, instants.map { |_, payload| payload.values_at(:host, :port, :protocol, :reason) }]
  end

  # @behavior OB-151
  def test_a_refused_http_request_is_recorded_with_what_refused_it
    results = %w[http://other.test/v1/a http://api.test/v2/a http://api.test/v1/secret].map do |url|
      http_denials(http_ruled_sandbox(PUBLIC), url)
    end

    assert_equal [["Errno::EACCES", [["other.test", 80, "http", "endpoint"]]],
                  ["Errno::EACCES", [["api.test", 80, "http", "rule"]]],
                  ["Errno::EACCES", [["api.test", 80, "http", "denied"]]]], results,
                 "a guest's Net::HTTP.get must read Errno::EACCES and record one net:deny_access, its reason " \
                 "endpoint for a host no endpoint names, rule for a path none allows, and denied for one denied"
  end

  # @behavior OB-152
  def test_an_http_request_is_refused_for_its_address_only_once_none_is_left
    mock = mock_resolving({ "api.test" => [PRIVATE, PUBLIC] })
    mock.refuse(PUBLIC, 80, Errno::ECONNREFUSED)
    url = "http://api.test/v1/a"

    assert_equal [["Errno::EACCES", [["api.test", 80, "http", "address"]]], ["Errno::ECONNREFUSED", []]],
                 [http_denials(http_ruled_sandbox(PRIVATE, OTHER_PRIVATE), url),
                  http_denials(http_ruled_sandbox(mock:), url)],
                 "a guest's Net::HTTP.get to a name with two private addresses its endpoint does not lead to must " \
                 "record one net:deny_access with reason address, and none once a public one was dialed"
  end

  # The execution of a GET of api.test in +sandbox+, the name answered only
  # once the guest waits on it.
  def get_while_held(sandbox, mock)
    mock.hold("api.test") do
      thread = Thread.new { sandbox.eval(format(RESCUE_SCRIPT, 'Net::HTTP.get(URI("http://api.test/v1/a"))')) }
      wait_until_run_waits("api.test's request neither waited nor ended", sandbox, thread)
      thread
    end.value
  end

  # @behavior OB-152
  def test_a_request_refused_after_a_slow_lookup_is_recorded_under_its_own_span
    mock = mock_resolving({ "api.test" => PRIVATE })
    events = get_while_held(http_ruled_sandbox(mock:), mock).events
    request = events.find { |event| event.name == "net:http_request" }
    instant = events.find { |event| event.phase == :instant }

    assert_equal [request.id, "address"], [instant&.parent_id, instant&.payload&.fetch(:reason)],
                 "a guest's Net::HTTP.get refused for its address once a slow lookup answered must record its " \
                 "net:deny_access under its own net:http_request span"
  end
end
