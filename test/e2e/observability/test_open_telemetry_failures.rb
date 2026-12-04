# frozen_string_literal: true

require "test_helper"
require "opentelemetry/sdk"

# E2E — which spans the OpenTelemetry subscriber marks as failed: one ended
# by an exception or by a response from 400 up, and not one the run cut off.
class TestObservabilityOpenTelemetryFailures < Minitest::Test
  include E2eGuestHelper
  include NetworkLoopback
  include NetworkSandboxes

  GET = 'Net::HTTP.new("127.0.0.1", %<port>d).get("%<path>s").code'
  NOT_FOUND = "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n"

  def setup
    @exporter = OpenTelemetry::SDK::Trace::Export::InMemorySpanExporter.new
    provider = OpenTelemetry::SDK::Trace::TracerProvider.new
    provider.add_span_processor(OpenTelemetry::SDK::Trace::Export::SimpleSpanProcessor.new(@exporter))
    @subscriber = Kobako::OpenTelemetry::Subscriber.new(tracer_provider: provider)
  end

  # The span named +name+ that +execution+'s record becomes.
  def span_of(execution, name)
    @subscriber.emit(execution, nil)
    @exporter.finished_spans.find { |span| span.name == name }
  end

  # A loopback server answering one request with a 200 head whose body never
  # comes, holding the connection until the block returns.
  def with_stalled_body_server
    server = TCPServer.new("127.0.0.1", 0)
    thread = Thread.new { stall_body(server.accept) }
    yield server.addr[1]
  ensure
    held = thread&.join(10)&.value
    held&.close
    server&.close
  end

  def stall_body(client)
    client.gets("\r\n\r\n")
    client.write("HTTP/1.1 200 OK\r\ncontent-length: 100\r\n\r\nok")
    client
  end

  # @behavior OB-073
  def test_a_response_of_404_marks_its_span_as_an_error_by_its_status
    with_answering_server(NOT_FOUND) do |port|
      span = span_of(http_sandbox(port).eval(format(GET, port: port, path: "/missing")), "GET")

      assert_equal [OpenTelemetry::Trace::Status::ERROR, "", "404", []],
                   [span&.status&.code, span&.status&.description, span&.attributes&.fetch("error.type", nil),
                    span&.events.to_a],
                   "a guest's Net::HTTP#get answered 404 must end its span with an error status of no " \
                   "description, error.type 404, and no exception event"
    end
  end

  # @behavior OB-074
  def test_a_failed_span_carries_its_exceptions_class_as_its_error_type
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0)
    error = assert_raises(Kobako::SandboxError) { sandbox.eval('raise "boom"') }

    assert_equal "RuntimeError", span_of(error.execution, "sandbox:invocation")&.attributes&.fetch("error.type", nil),
                 "a script raising RuntimeError must end its root span with error.type RuntimeError"
  end

  # @behavior OB-086
  def test_a_request_the_run_cuts_off_carries_its_status_without_failing
    with_stalled_body_server do |port|
      error = assert_raises(Kobako::TimeoutError) do
        http_sandbox(port, timeout: 0.2).eval(format(GET, port: port, path: "/"))
      end
      span = span_of(error.execution, "GET")
      kept = span&.attributes.to_h.values_at("http.response.status_code", "kobako.forced", "error.type")

      assert_equal [200, true, nil, OpenTelemetry::Trace::Status::UNSET], [*kept, span&.status&.code],
                   "a guest's Net::HTTP#get answered 200 whose body the run's timeout cut off must become a span " \
                   "carrying the status and kobako.forced, with no error.type and its status unset"
    end
  end
end
