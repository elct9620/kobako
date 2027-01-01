# frozen_string_literal: true

require "test_helper"
require "opentelemetry/sdk"

# E2E — the OpenTelemetry subscriber kobako ships, turning each sampled run
# of the real Guest Binary into spans on a tracer provider whose spans an
# in-memory exporter keeps.
class TestObservabilityOpenTelemetry < Minitest::Test
  include E2eGuestHelper
  include ChildProcess
  include ExportedSpans

  def setup
    @provider = exporting_provider
  end

  def sandbox
    subscriber = Kobako::OpenTelemetry::Subscriber.new(tracer_provider: @provider)
    Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, subscribers: [subscriber])
  end

  # +event+'s time as the Integer nanoseconds since the epoch a span records.
  def at(execution, event) = ((execution.started_at + event.time).to_r * 1_000_000_000).to_i

  def spans = exporter.finished_spans.to_h { |span| [span.name, span] }

  def throw_out_of_a_run
    box = sandbox.bind("Host::Throw", -> { throw :out, 42 })
    catch(:out) { box.eval("Host::Throw.call") }
  end

  # @behavior OB-027
  def test_an_open_telemetry_subscriber_turns_a_sampled_run_into_spans
    sandbox.eval("1 + 1")
    root = spans.fetch("sandbox:invocation")

    assert_equal({ "sandbox:instantiate" => root.span_id, "sandbox:guest" => root.span_id },
                 spans.except("sandbox:invocation").transform_values(&:parent_span_id),
                 "a sampled #eval handed to the OpenTelemetry subscriber must end a sandbox:invocation span " \
                 "whose children are sandbox:instantiate and sandbox:guest")
  end

  # @behavior OB-028
  def test_each_span_keeps_the_times_its_run_recorded
    execution = sandbox.eval("1 + 1")
    times = execution.events.group_by(&:name).transform_values { |pair| pair.map { |event| at(execution, event) } }

    assert_equal times, spans.transform_values { |span| [span.start_timestamp, span.end_timestamp] },
                 "each span must start at the Execution's started_at plus its entry's time and end at its exit's"
  end

  # @behavior OB-029
  def test_the_root_span_is_a_child_of_the_callers_current_span
    request = @provider.tracer("host").in_span("request") do |span|
      sandbox.eval("1 + 1")
      span
    end

    assert_equal [request.context.trace_id, request.context.span_id],
                 spans.fetch("sandbox:invocation").then { |root| [root.trace_id, root.parent_span_id] },
                 "a run evaluated inside the Host App's current span must join its trace as that span's child"
  end

  # @behavior OB-031
  def test_a_failed_runs_root_span_carries_an_error_status_and_an_exception_event
    assert_raises(Kobako::SandboxError) { sandbox.eval('raise "boom"') }
    root = spans.fetch("sandbox:invocation")
    event = root.events.find { |candidate| candidate.name == "exception" }
    expected = { "exception.type" => "RuntimeError", "exception.message" => "boom" }

    assert_equal [OpenTelemetry::Trace::Status::ERROR, expected],
                 [root.status.code, event&.attributes],
                 "a script raising RuntimeError must end its root span with an error status and an exception " \
                 "event naming RuntimeError and its message"
  end

  # @behavior OB-032
  def test_a_throw_out_of_a_run_leaves_the_root_spans_status_unset
    assert_equal 42, throw_out_of_a_run, "a Service's throw :out, 42 must still reach catch(:out)"
    root = spans.fetch("sandbox:invocation")

    assert_equal [OpenTelemetry::Trace::Status::UNSET, "throw"], [root.status.code, root.attributes["kobako.aborted"]],
                 "a run a Service's throw left must end its root span with its status unset and kobako.aborted " \
                 "as throw"
  end

  # A child that builds a subscriber with no tracer provider after
  # configuring the global one, and prints the names of the spans it ends.
  GLOBAL_PROVIDER = <<~RUBY
    require "kobako"
    require "opentelemetry/sdk"
    exporter = OpenTelemetry::SDK::Trace::Export::InMemorySpanExporter.new
    OpenTelemetry::SDK.configure do |config|
      config.add_span_processor(OpenTelemetry::SDK::Trace::Export::SimpleSpanProcessor.new(exporter))
    end
    Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), sample_rate: 1.0,
                        subscribers: [Kobako::OpenTelemetry::Subscriber.new]).eval("1 + 1")
    print exporter.finished_spans.map(&:name).sort.join(",")
  RUBY

  # @behavior OB-033
  def test_a_subscriber_built_without_a_tracer_provider_takes_the_global_one
    assert_equal "sandbox:guest,sandbox:instantiate,sandbox:invocation", run_ruby(GLOBAL_PROVIDER),
                 "a subscriber built with no tracer_provider must end a run's spans on the global tracer provider"
  end

  # A child whose load path holds no OpenTelemetry gem, printing what
  # building a subscriber raised.
  WITHOUT_API = <<~RUBY
    begin
      $LOAD_PATH.reject! { |path| path.include?("/opentelemetry-") }
      require "kobako"
      Kobako::OpenTelemetry::Subscriber.new
    rescue LoadError => e
      print e.message
    end
  RUBY

  # @behavior OB-058
  def test_an_open_telemetry_subscriber_names_a_guest_span_by_its_label
    sandbox.eval('Kobako.instrument("parse", rows: 2) { 1 }')
    span = spans.fetch("parse", nil)

    assert_equal ["kobako.guest", { "rows" => 2 }],
                 [span&.instrumentation_scope&.name, span&.attributes],
                 "a guest's Kobako.instrument(\"parse\", rows: 2) must become a span named parse, from the tracer " \
                 "kobako.guest, carrying the attribute rows"
  end

  # @behavior OB-034
  def test_building_an_open_telemetry_subscriber_without_its_api_gem_is_refused
    assert_includes run_ruby(WITHOUT_API), "opentelemetry-api",
                    "building Kobako::OpenTelemetry::Subscriber where opentelemetry-api cannot load must raise a " \
                    "LoadError naming that gem"
  end
end

# E2E — the trace a run Sandbox#open starts: its own, since the process runs
# on a Thread of its own, apart from the Host App's current span.
class TestObservabilityOpenTelemetryProcess < Minitest::Test
  include E2eGuestHelper
  include ExportedSpans

  def setup
    @provider = exporting_provider
    subscriber = Kobako::OpenTelemetry::Subscriber.new(tracer_provider: @provider)
    @sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, subscribers: [subscriber])
  end

  # The context of a Host App span a run Sandbox#open started inside, and the
  # root span that run became once it ended.
  def opened_inside_a_span
    request, waiter = @provider.tracer("host").in_span("request") do |span|
      [span.context, @sandbox.open("-e", "1", in: :null, out: :capture, err: :capture).last]
    end
    assert waiter.join(Handshake::MAX_WAIT), "the process never ended within #{Handshake::MAX_WAIT} s"
    [request, exporter.finished_spans.find { |span| span.name == "sandbox:invocation" }]
  end

  # @behavior OB-114
  def test_a_process_root_span_is_a_child_of_the_span_current_where_it_was_opened
    request, root = opened_inside_a_span

    assert_equal [request.trace_id, request.span_id], [root&.trace_id, root&.parent_span_id],
                 "a run Sandbox#open started inside the Host App's current span must become a span whose parent " \
                 "is that span, though the process ended on a Thread of its own"
  end
end
