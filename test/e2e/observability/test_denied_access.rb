# frozen_string_literal: true

require "test_helper"
require "opentelemetry/sdk"

# E2E — an access the egress rules refuse a guest running in the real Guest
# Binary, recorded as one net:deny_access instant saying why, while the guest
# reads the error it always read.
class TestObservabilityDeniedAccess < Minitest::Test
  include DeniedAccess
  include E2eGuestHelper
  include ExportedSpans
  include NetworkSandboxes

  # TEST-NET-3, an address no endpoint of these tests holds.
  LITERAL = "203.0.113.9"

  # A sampled Sandbox reaching only db.test at 5432 over TCP, a name that
  # resolves to a private address its endpoint does not lead to.
  def sandbox
    mock_sandbox(mock_resolving({ "db.test" => PRIVATE }), sample_rate: 1.0) do |net|
      net.endpoint "db.test", port: 5432, protocol: :tcp
    end
  end

  # The attributes of each refusal exported on +span+, and whether it stands
  # within the time the span lasted.
  def denials_on(span)
    period = span.start_timestamp..span.end_timestamp
    span.events.select { |event| event.name == "net:deny_access" }
        .map { |event| [event.attributes, period.cover?(event.timestamp)] }
  end

  # @behavior OB-147
  def test_a_connect_no_endpoint_opens_is_recorded_once_for_tcp_and_udp
    connects = { "tcp" => "TCPSocket.new(#{LITERAL.dump}, 5432)",
                 "udp" => "UDPSocket.new.connect(#{LITERAL.dump}, 53)" }
    actual = connects.values.map { |script| denials(sandbox, script) }

    expected = connects.keys.zip([5432, 53]).map do |protocol, port|
      ["Errno::EACCES", [["net:deny_access", { host: LITERAL, port:, protocol:, reason: "endpoint" }]]]
    end
    assert_equal expected, actual,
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

  # The payload of the one refusal the run recorded as +script+ reached for
  # api.test, which an endpoint allows over HTTP and TCP and the +hook+ policy
  # refuses.
  def policy_denial(hook, script)
    policy_sandbox = mock_sandbox(mock_resolving({ "api.test" => PUBLIC }), sample_rate: 1.0) do |net|
      net.endpoint "api.test", port: 80
      net.endpoint "api.test", port: 5432, protocol: :tcp
      net.policy(hook) { false }
    end
    _, instants = denials(policy_sandbox, script)
    instants.map(&:last)
  end

  # @behavior OB-153
  def test_an_access_each_policy_refuses_is_recorded_once
    tcp = 'TCPSocket.new("api.test", 5432)'
    http = 'Net::HTTP.get(URI("http://api.test/"))'
    payloads = [[:resolve, tcp], [:connect, tcp], [:resolve, http], [:connect, http], [:request, http]]
               .map { |hook, script| policy_denial(hook, script) }

    over_http = [{ host: "api.test", port: 80, protocol: "http", reason: "policy" }]
    assert_equal [[{ host: "api.test", reason: "policy" }],
                  [{ host: "api.test", port: 5432, protocol: "tcp", reason: "policy" }],
                  over_http, over_http, over_http], payloads,
                 "an access an endpoint allows and a net.policy(:resolve), (:connect), or (:request) block refuses " \
                 "must record one net:deny_access with reason policy, by TCPSocket.new and by Net::HTTP.get alike"
  end

  # @behavior OB-150
  def test_a_refusal_becomes_an_event_on_the_connects_span
    @subscriber = Kobako::OpenTelemetry::Subscriber.new(tracer_provider: exporting_provider)
    span = export_span(sandbox.eval(format(RESCUE_SCRIPT, 'TCPSocket.new("db.test", 5432)')), "net:connect")

    assert_equal [[{ "kobako.host" => "db.test", "kobako.port" => 5432, "kobako.protocol" => "tcp",
                     "kobako.reason" => "address", "kobako.count" => 1 }, true]], denials_on(span),
                 "a refused TCPSocket.new must become one net:deny_access event on its net:connect span, carrying " \
                 "the refusal under the kobako. prefix and a count of 1 at a time within the span"
  end

  # Looks a.test up three times and b.test once, no endpoint naming either.
  LOOKUPS = <<~RUBY
    %w[a.test b.test a.test a.test].each do |name|
      Addrinfo.getaddrinfo(name, 80, nil, :STREAM)
    rescue Socket::ResolutionError
    end
  RUBY

  # The nanosecond each instant of +execution+ was recorded at, in order.
  def instant_timestamps(execution)
    execution.events.select { |event| event.phase == :instant }
             .map { |event| ((execution.started_at + event.time).to_r * 1_000_000_000).to_i }
  end

  # @behavior OB-154
  def test_refusals_alike_become_one_event_with_their_count
    @subscriber = Kobako::OpenTelemetry::Subscriber.new(tracer_provider: exporting_provider)
    execution = sandbox.eval(LOOKUPS)
    events = export_span(execution, "sandbox:guest").events

    assert_equal [["a.test", 3], ["b.test", 1]],
                 events.map { |event| event.attributes.values_at("kobako.host", "kobako.count") },
                 "three refused lookups of a.test and one of b.test must become one net:deny_access event for " \
                 "each name on the sandbox:guest span, its kobako.count saying how many"
    assert_equal instant_timestamps(execution).first(2), events.map(&:timestamp),
                 "an event standing for refusals alike must carry the time of the first of them"
  end
end
