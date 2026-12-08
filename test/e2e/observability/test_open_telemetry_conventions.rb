# frozen_string_literal: true

require "test_helper"
require "opentelemetry/sdk"

# E2E — the words the OpenTelemetry subscriber gives a run's spans: an HTTP
# request as the semantic conventions name a client span, a connect by its
# peer, and each entry's payload as the span starts.
class TestObservabilityOpenTelemetryConventions < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs
  include ExportedSpans

  GET = 'Net::HTTP.new("127.0.0.1", %<port>d).get("%<path>s").code'
  HTTPS_GET = "Net::HTTP.start(%<name>p, 443, use_ssl: true) { |http| http.get(%<path>p).code }"
  CONNECT = <<~RUBY
    Addrinfo.getaddrinfo("localhost", nil, nil, :STREAM)
    TCPSocket.new(%<address>p, %<port>d).close
  RUBY

  def setup
    @sampler = ExportedSpans::KeepsStarts.new
    @provider = exporting_provider(sampler: @sampler)
    @subscriber = Kobako::OpenTelemetry::Subscriber.new(tracer_provider: @provider)
  end

  # The Execution of a guest's Net::HTTP#get of +path+ from a peer answering
  # `created`.
  def get(path)
    with_http_peer { |port, _seen, mock| http_sandbox(port, network: mock).eval(format(GET, port: port, path: path)) }
  end

  # The Execution of a guest's HTTPS GET of +path+ from a peer ending TLS
  # as SERVER_NAME.
  def get_over_tls(path)
    with_tls_peer do |port, _seen, mock|
      sandbox = mock_sandbox(mock) { |net| net.endpoint SERVER_NAME, port: port }
      sandbox.eval(format(HTTPS_GET, name: SERVER_NAME, path: path))
    end
  end

  # The virtual address a guest's lookup of `localhost` hands out for the one
  # address connect_to_localhost answers it with.
  LOCALHOST = "198.18.0.0"

  # The Execution of a guest's TCPSocket.new to the address its lookup of
  # `localhost` handed out, the lookup answered with the address a peer
  # answers.
  def connect_to_localhost
    with_idle_peer do |port, mock|
      mock.resolve("localhost", to: ADDRESS)
      sandbox = mock_sandbox(mock) { |net| net.endpoint "localhost", port: port, protocol: :tcp, addresses: [:local] }
      sandbox.eval(format(CONNECT, address: LOCALHOST, port: port))
    end
  end

  # Run the block with the known methods listed as +methods+, then as they were.
  def with_known_methods(methods)
    original = ENV.fetch("OTEL_INSTRUMENTATION_HTTP_KNOWN_METHODS", nil)
    ENV["OTEL_INSTRUMENTATION_HTTP_KNOWN_METHODS"] = methods
    yield
  ensure
    ENV["OTEL_INSTRUMENTATION_HTTP_KNOWN_METHODS"] = original
  end

  # @behavior OB-071
  def test_a_span_starts_with_what_its_entry_carried
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0).bind("Host::Audit", -> { 1 })
    export_span(sandbox.eval("Host::Audit.call"), "service:call")

    assert_equal({ "kobako.target" => "Host::Audit", "kobako.method" => "call" }, @sampler.started["service:call"],
                 "a guest's Host::Audit.call must start its service:call span with kobako.target and " \
                 "kobako.method, so a sampler reads them")
  end

  # @behavior OB-072
  def test_an_http_request_becomes_a_client_span_named_by_its_method
    span = export_span(get("/greeting?lang=en"), "GET")
    expected = { "http.request.method" => "GET", "server.address" => ADDRESS, "server.port" => PORT,
                 "url.full" => "http://#{ADDRESS}:#{PORT}/greeting?lang=en", "http.response.status_code" => 201 }

    assert_equal [:client, expected, OpenTelemetry::Trace::Status::UNSET],
                 [span&.kind, span&.attributes, span&.status&.code],
                 "a guest's Net::HTTP#get answered 201 must become a client span named GET carrying the " \
                 "method, the server, the URL, and the status, with its status unset"
  end

  # @behavior OB-082
  def test_the_known_methods_a_host_app_lists_replace_the_conventions_list
    execution = get("/")
    span = with_known_methods("POST") { export_span(execution, "HTTP") }

    assert_equal({ "http.request.method" => "_OTHER", "http.request.method_original" => "GET" },
                 span&.attributes&.slice("http.request.method", "http.request.method_original"),
                 "a guest's Net::HTTP#get handed to the subscriber while OTEL_INSTRUMENTATION_HTTP_KNOWN_METHODS " \
                 "lists only POST must become a span named HTTP carrying _OTHER and the original GET")
  end

  # @behavior OB-075
  def test_a_signature_in_a_requests_query_stays_out_of_its_span
    span = export_span(get("/greeting?sig=secret&si%67=secret&lang=en"), "GET")

    assert_equal "http://#{ADDRESS}:#{PORT}/greeting?sig=REDACTED&si%67=REDACTED&lang=en",
                 span&.attributes&.fetch("url.full", nil),
                 "a guest's Net::HTTP#get of a URL whose query carries sig=secret, once plain and once with " \
                 "its key in percent escapes, must record url.full with both REDACTED and the rest as named"
  end

  # @behavior OB-072 OB-075
  def test_an_https_request_names_its_scheme_and_port_in_its_span
    span = export_span(get_over_tls("/greeting?sig=secret&lang=en"), "GET")

    assert_equal [SERVER_NAME, 443, "https://#{SERVER_NAME}/greeting?sig=REDACTED&lang=en", 200],
                 span&.attributes&.values_at("server.address", "server.port", "url.full", "http.response.status_code"),
                 "a guest's Net::HTTP over TLS to #{SERVER_NAME} must become a span naming that server at 443 and " \
                 "url.full under https with its signature REDACTED, and the status it read back"
  end

  # @behavior OB-076
  def test_a_tcp_connect_carries_its_real_peers_address_and_port
    span = export_span(connect_to_localhost, "net:connect")

    assert_equal({ "kobako.address" => "#{LOCALHOST}:#{PORT}", "network.peer.address" => ADDRESS,
                   "network.peer.port" => PORT }, span&.attributes,
                 "a guest's TCPSocket.new to the address its lookup of localhost handed out must become a " \
                 "net:connect span carrying the real address it dialed as network.peer.address and " \
                 "network.peer.port, and the address the guest named as kobako.address")
  end

  # @behavior OB-090
  def test_a_guest_span_that_left_fields_out_carries_how_many
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0)
    execution = sandbox.eval(%(Kobako.instrument("parse", a: "y" * 3000, b: "y" * 3000) { 1 }))
    attributes = export_span(execution, "parse")&.attributes

    assert_equal [["a"], 1], [attributes&.keys&.grep_v(/\Akobako\./), attributes&.dig("kobako.dropped_fields")],
                 "a guest's Kobako.instrument(\"parse\") with two 3000-byte text fields must become a span " \
                 "carrying the first field and kobako.dropped_fields 1"
  end

  # @behavior OB-104
  def test_a_guest_field_with_an_empty_key_or_no_value_is_left_out_and_counted
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0)
    execution = sandbox.eval(%(Kobako.instrument("parse", "" => 1, gone: nil, rows: 2) { 1 }))
    attributes = export_span(execution, "parse")&.attributes

    assert_equal({ "rows" => 2, "kobako.dropped_fields" => 2 }, attributes,
                 "a guest's Kobako.instrument(\"parse\") with a field under the empty key, gone: nil, and rows: 2 " \
                 "must become a span carrying rows and kobako.dropped_fields 2")
  end
end
