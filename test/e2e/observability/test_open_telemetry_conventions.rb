# frozen_string_literal: true

require "test_helper"
require "opentelemetry/sdk"

# E2E — the words the OpenTelemetry subscriber gives a run's spans: an HTTP
# request as the semantic conventions name a client span, a connect by its
# peer, and each entry's payload as the span starts.
class TestObservabilityOpenTelemetryConventions < Minitest::Test
  include E2eGuestHelper
  include NetworkLoopback
  include NetworkSandboxes

  # A sampler that keeps every span and what each one started with.
  class KeepsStarts
    attr_reader :started

    def initialize = @started = {}

    def should_sample?(name:, attributes:, **rest)
      @started[name] = attributes
      OpenTelemetry::SDK::Trace::Samplers::ALWAYS_ON.should_sample?(name: name, attributes: attributes, **rest)
    end

    def description = "KeepsStarts"
  end

  GET = 'Net::HTTP.new("127.0.0.1", %<port>d).get("%<path>s").code'
  CONNECT = <<~RUBY
    Addrinfo.getaddrinfo("localhost", nil, nil, :STREAM)
    TCPSocket.new(%<address>p, %<port>d).close
  RUBY

  def setup
    @exporter = OpenTelemetry::SDK::Trace::Export::InMemorySpanExporter.new
    @sampler = KeepsStarts.new
    @provider = OpenTelemetry::SDK::Trace::TracerProvider.new(sampler: @sampler)
    @provider.add_span_processor(OpenTelemetry::SDK::Trace::Export::SimpleSpanProcessor.new(@exporter))
    @subscriber = Kobako::OpenTelemetry::Subscriber.new(tracer_provider: @provider)
  end

  # The span named +name+ that +execution+'s record becomes.
  def span_of(execution, name)
    @subscriber.emit(execution, nil)
    @exporter.finished_spans.find { |span| span.name == name }
  end

  def get(port, path) = http_sandbox(port).eval(format(GET, port: port, path: path))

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
    span_of(sandbox.eval("Host::Audit.call"), "service:call")

    assert_equal({ "kobako.target" => "Host::Audit", "kobako.method" => "call" }, @sampler.started["service:call"],
                 "a guest's Host::Audit.call must start its service:call span with kobako.target and " \
                 "kobako.method, so a sampler reads them")
  end

  # @behavior OB-072
  def test_an_http_request_becomes_a_client_span_named_by_its_method
    with_http_server do |port, _seen|
      span = span_of(get(port, "/greeting?lang=en"), "GET")
      expected = { "http.request.method" => "GET", "server.address" => "127.0.0.1", "server.port" => port,
                   "url.full" => "http://127.0.0.1:#{port}/greeting?lang=en", "http.response.status_code" => 201 }

      assert_equal [:client, expected, OpenTelemetry::Trace::Status::UNSET],
                   [span&.kind, span&.attributes, span&.status&.code],
                   "a guest's Net::HTTP#get answered 201 must become a client span named GET carrying the " \
                   "method, the server, the URL, and the status, with its status unset"
    end
  end

  # @behavior OB-082
  def test_the_known_methods_a_host_app_lists_replace_the_conventions_list
    with_http_server do |port, _seen|
      execution = get(port, "/")
      span = with_known_methods("POST") { span_of(execution, "HTTP") }

      assert_equal({ "http.request.method" => "_OTHER", "http.request.method_original" => "GET" },
                   span&.attributes&.slice("http.request.method", "http.request.method_original"),
                   "a guest's Net::HTTP#get handed to the subscriber while OTEL_INSTRUMENTATION_HTTP_KNOWN_METHODS " \
                   "lists only POST must become a span named HTTP carrying _OTHER and the original GET")
    end
  end

  # @behavior OB-075
  def test_a_signature_in_a_requests_query_stays_out_of_its_span
    with_http_server do |port, _seen|
      span = span_of(get(port, "/greeting?sig=secret&si%67=secret&lang=en"), "GET")

      assert_equal "http://127.0.0.1:#{port}/greeting?sig=REDACTED&si%67=REDACTED&lang=en",
                   span&.attributes&.fetch("url.full", nil),
                   "a guest's Net::HTTP#get of a URL whose query carries sig=secret, once plain and once with " \
                   "its key in percent escapes, must record url.full with both REDACTED and the rest as named"
    end
  end

  # @behavior OB-076
  def test_a_tcp_connect_carries_its_real_peers_address_and_port
    with_listening_server do |port|
      virtual = localhost_virtual_address("127.0.0.1")
      execution = localhost_sandbox(port).eval(format(CONNECT, address: virtual, port: port))
      span = span_of(execution, "net:connect")

      assert_equal({ "kobako.address" => "#{virtual}:#{port}", "network.peer.address" => "127.0.0.1",
                     "network.peer.port" => port }, span&.attributes,
                   "a guest's TCPSocket.new to the address its lookup of localhost handed out must become a " \
                   "net:connect span carrying the real address it dialed as network.peer.address and " \
                   "network.peer.port, and the address the guest named as kobako.address")
    end
  end

  # @behavior OB-090
  def test_a_guest_span_that_left_fields_out_carries_how_many
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0)
    execution = sandbox.eval(%(Kobako.instrument("parse", a: "y" * 3000, b: "y" * 3000) { 1 }))
    attributes = span_of(execution, "parse")&.attributes

    assert_equal [["a"], 1], [attributes&.keys&.grep_v(/\Akobako\./), attributes&.dig("kobako.dropped_fields")],
                 "a guest's Kobako.instrument(\"parse\") with two 3000-byte text fields must become a span " \
                 "carrying the first field and kobako.dropped_fields 1"
  end

  # @behavior OB-104
  def test_a_guest_field_with_an_empty_key_is_left_out_and_counted
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0)
    execution = sandbox.eval(%(Kobako.instrument("parse", "" => 1, rows: 2) { 1 }))
    attributes = span_of(execution, "parse")&.attributes

    assert_equal({ "rows" => 2, "kobako.dropped_fields" => 1 }, attributes,
                 "a guest's Kobako.instrument(\"parse\") with a field under the empty key and rows: 2 must become a " \
                 "span carrying rows and kobako.dropped_fields 1, and no attribute with an empty key")
  end
end
