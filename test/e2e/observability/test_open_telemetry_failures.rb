# frozen_string_literal: true

require "test_helper"
require "opentelemetry/sdk"

# E2E — which spans the OpenTelemetry subscriber marks as failed: one ended
# by an exception or by a response from 400 up, and not one the run cut off.
class TestObservabilityOpenTelemetryFailures < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs
  include ExportedSpans
  include Handshake

  GET = 'Net::HTTP.new("127.0.0.1", %<port>d).get("%<path>s").code'
  NOT_FOUND = "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n"

  def setup
    @subscriber = Kobako::OpenTelemetry::Subscriber.new(tracer_provider: exporting_provider)
  end

  # A peer answering one request with a 200 head whose body never comes,
  # holding the connection until the block returns.
  def with_stalled_body_peer(&block)
    with_peers(lambda { |peer|
      peer.gets("\r\n\r\n")
      peer.write("HTTP/1.1 200 OK\r\ncontent-length: 100\r\n\r\nok")
    }, &block)
  end

  # Open +script+ and wait for its process to end.
  def open_to_its_end(sandbox, script)
    waiter = sandbox.open("-e", script, in: :null, out: :capture, err: :capture).last
    within("the end of the process running #{script.inspect}") { waiter.value }
  end

  # A root span's exit code, status, and error type.
  def exit_of(root) = [root.attributes["process.exit.code"], root.status.code, root.attributes["error.type"]]

  # @behavior OB-115
  def test_a_process_root_span_carries_its_exit_status_and_fails_on_one_other_than_zero
    sandbox = Kobako::Sandbox.new(sample_rate: 1.0, subscribers: [@subscriber])
    [0, 3].each { |code| open_to_its_end(sandbox, "exit #{code}") }
    sandbox.eval("3")
    roots = exporter.finished_spans.select { |span| span.name == "sandbox:invocation" }.map { |root| exit_of(root) }

    assert_equal [[0, OpenTelemetry::Trace::Status::UNSET, nil], [3, OpenTelemetry::Trace::Status::ERROR, "3"],
                  [nil, OpenTelemetry::Trace::Status::UNSET, nil]],
                 roots,
                 "a process exiting 0 or 3 must carry process.exit.code on its root span, the one of 3 failing with " \
                 "error.type 3, while an evaluation answering 3 carries no exit code"
  end

  # @behavior OB-073
  def test_a_response_of_404_marks_its_span_as_an_error_by_its_status
    with_answering_peers(NOT_FOUND) do |port, mock|
      span = export_span(http_sandbox(port, network: mock).eval(format(GET, port:, path: "/missing")), "GET")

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

    root = export_span(error.execution, "sandbox:invocation")
    assert_equal "RuntimeError", root&.attributes&.fetch("error.type", nil),
                 "a script raising RuntimeError must end its root span with error.type RuntimeError"
  end

  # @behavior OB-086
  def test_a_request_the_run_cuts_off_carries_its_status_without_failing
    with_stalled_body_peer do |port, mock|
      error = assert_raises(Kobako::TimeoutError) do
        http_sandbox(port, timeout: 0.2, network: mock).eval(format(GET, port:, path: "/"))
      end
      span = export_span(error.execution, "GET")
      attributes = span&.attributes.to_h.values_at("http.response.status_code", "kobako.forced", "error.type")

      assert_equal [200, true, nil, OpenTelemetry::Trace::Status::UNSET], [*attributes, span&.status&.code],
                   "a guest's Net::HTTP#get answered 200 whose body the run's timeout cut off must become a span " \
                   "carrying the status and kobako.forced, with no error.type and its status unset"
    end
  end
end
