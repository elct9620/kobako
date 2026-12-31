# frozen_string_literal: true

require "test_helper"
require "opentelemetry/sdk"

# E2E — an access the egress rules refuse a guest running in the real Guest
# Binary, recorded as one net:deny_access instant saying why, while the guest
# reads the error it always read.
class TestObservabilityDeniedAccess < Minitest::Test
  include E2eGuestHelper
  include ExportedSpans
  include NetworkSandboxes

  PRIVATE = "10.0.0.7"
  OTHER_PRIVATE = "10.0.0.8"
  PUBLIC = "93.184.216.34"
  # TEST-NET-3, an address no endpoint of these tests holds.
  LITERAL = "203.0.113.9"

  RESCUING = <<~RUBY
    begin
      %s
      :reached
    rescue StandardError => e
      e.class.to_s
    end
  RUBY

  # A sampled Sandbox reaching only db.test at 5432 over TCP, a name that
  # resolves to a private address its endpoint does not lead to.
  def sandbox
    mock_sandbox(mock_resolving({ "db.test" => PRIVATE }), sample_rate: 1.0) do |net|
      net.endpoint "db.test", port: 5432, protocol: :tcp
    end
  end

  # What the guest read as it ran +script+ in +sandbox+, and the payload of
  # each refusal the run recorded.
  def denials(sandbox, script)
    execution = sandbox.eval(format(RESCUING, script))
    instants = execution.events.select { |event| event.phase == :instant }
    [execution.value, instants.map { |event| [event.name, event.payload] }]
  end

  # The attributes of each refusal exported on +span+, and whether it stands
  # within the time the span lasted.
  def denials_on(span)
    lasted = span.start_timestamp..span.end_timestamp
    span.events.select { |event| event.name == "net:deny_access" }
        .map { |event| [event.attributes, lasted.cover?(event.timestamp)] }
  end

  # @behavior OB-147
  def test_a_connect_no_endpoint_opens_is_recorded_once_for_tcp_and_udp
    connects = { "tcp" => "TCPSocket.new(#{LITERAL.dump}, 5432)",
                 "udp" => "UDPSocket.new.connect(#{LITERAL.dump}, 53)" }
    seen = connects.values.map { |script| denials(sandbox, script) }

    expected = connects.keys.zip([5432, 53]).map do |protocol, port|
      ["Errno::EACCES", [["net:deny_access", { host: LITERAL, port:, protocol:, reason: "endpoint" }]]]
    end
    assert_equal expected, seen,
                 "a guest's TCPSocket.new and UDPSocket#connect to an address no endpoint holds must each read " \
                 "Errno::EACCES and record one net:deny_access with its host, port, protocol, and reason endpoint"
  end

  # @behavior OB-148
  def test_a_lookup_no_endpoint_names_is_recorded_once
    value, instants = denials(sandbox, 'Addrinfo.getaddrinfo("other.test", 80, nil, :STREAM)')

    assert_equal ["Socket::ResolutionError", [["net:deny_access", { host: "other.test", reason: "endpoint" }]]],
                 [value, instants],
                 "a guest's lookup of a name no endpoint names must fail as an unknown name does and record one " \
                 "net:deny_access with the name as host, reason endpoint, and no port"
  end

  # @behavior OB-149
  def test_a_name_leading_to_an_address_its_endpoint_does_not_is_refused_for_its_address
    value, instants = denials(sandbox, 'TCPSocket.new("db.test", 5432)')

    assert_equal ["Errno::EACCES", [["net:deny_access", { host: "db.test", port: 5432, protocol: "tcp",
                                                          reason: "address" }]]],
                 [value, instants],
                 "a guest's TCPSocket.new to a name resolving to a private address its endpoint does not lead to " \
                 "must read Errno::EACCES and record one net:deny_access with reason address"
  end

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
    seen = %w[http://other.test/v1/a http://api.test/v2/a http://api.test/v1/secret].map do |url|
      http_denials(http_ruled_sandbox(PUBLIC), url)
    end

    assert_equal [["Errno::EACCES", [["other.test", 80, "http", "endpoint"]]],
                  ["Errno::EACCES", [["api.test", 80, "http", "rule"]]],
                  ["Errno::EACCES", [["api.test", 80, "http", "denied"]]]], seen,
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

  # @behavior OB-150
  def test_a_refusal_becomes_an_event_on_the_connects_span
    @subscriber = Kobako::OpenTelemetry::Subscriber.new(tracer_provider: exporting_provider)
    span = export_span(sandbox.eval(format(RESCUING, 'TCPSocket.new("db.test", 5432)')), "net:connect")

    assert_equal [[{ "kobako.host" => "db.test", "kobako.port" => 5432, "kobako.protocol" => "tcp",
                     "kobako.reason" => "address" }, true]], denials_on(span),
                 "a refused TCPSocket.new must become one net:deny_access event on its net:connect span, carrying " \
                 "the refusal under the kobako. prefix at a time within the span"
  end
end
