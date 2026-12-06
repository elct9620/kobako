# frozen_string_literal: true

require "test_helper"

# E2E — a kill of the Thread running a run still reaches the subscribers,
# under both GVL modes. The run is a child process, so a kill that took the
# process down fails through its status.
class TestObservabilityKilledRun < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  KILL_INTO_A_SUBSCRIBER = <<~RUBY
    require "kobako"
    emits = []
    keeper = Object.new
    keeper.define_singleton_method(:emit) { |execution, error| emits << [execution, error] }
    started = Queue.new
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym, sample_rate: 1.0,
                                  subscribers: [keeper])
                             .bind("Host::Started", -> { started << true })
    runner = Thread.new { sandbox.eval("Host::Started.call; loop {}") }
    started.pop
    runner.kill.join
    execution, error = emits[0]
    print emits.size, " ", error.nil?, " ", execution.events.last.payload.map { |key, value| "\#{key}=\#{value}" }.join(",")
  RUBY

  KILL_BESIDE_A_FAILING_SUBSCRIBER = <<~RUBY
    require "kobako"
    $stderr.reopen($stdout)
    raiser = Object.new
    raiser.define_singleton_method(:emit) { |_execution, _error| raise ArgumentError, "subscriber failed" }
    started = Queue.new
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym, sample_rate: 1.0,
                                  subscribers: [raiser])
                             .bind("Host::Started", -> { started << true })
    runner = Thread.new { sandbox.eval("Host::Started.call; loop {}") }
    started.pop
    runner.kill.join
  RUBY

  KILL_INTO_OPEN_TELEMETRY = <<~RUBY
    require "kobako"
    require "opentelemetry/sdk"
    exporter = OpenTelemetry::SDK::Trace::Export::InMemorySpanExporter.new
    provider = OpenTelemetry::SDK::Trace::TracerProvider.new
    provider.add_span_processor(OpenTelemetry::SDK::Trace::Export::SimpleSpanProcessor.new(exporter))
    started = Queue.new
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym, sample_rate: 1.0,
                                  subscribers: [Kobako::OpenTelemetry::Subscriber.new(tracer_provider: provider)])
                             .bind("Host::Started", -> { started << true })
    runner = Thread.new { sandbox.eval("Host::Started.call; loop {}") }
    started.pop
    runner.kill.join
    root = exporter.finished_spans.find { |span| span.name == "sandbox:invocation" }
    print root.status.code == OpenTelemetry::Trace::Status::UNSET, " ", root.attributes["kobako.aborted"], " ",
          (root.events || []).size
  RUBY

  %i[hold release].each do |gvl|
    # @behavior OB-112
    define_method(:"test_a_kill_of_a_run_leaves_the_root_spans_status_unset_under_#{gvl}") do
      assert_equal "true fatal 0", run_ruby(KILL_INTO_OPEN_TELEMETRY, gvl.to_s),
                   "a kill of the Thread running Sandbox#eval with gvl: :#{gvl} must end the OpenTelemetry " \
                   "root span with its status unset, kobako.aborted as fatal, and no exception event"
    end

    # @behavior OB-110
    define_method(:"test_a_subscriber_failing_during_a_kill_leaves_a_warning_under_#{gvl}") do
      assert_equal "kobako: a subscriber raised while the run was left without an exception: " \
                   "ArgumentError: subscriber failed\n",
                   run_ruby(KILL_BESIDE_A_FAILING_SUBSCRIBER, gvl.to_s),
                   "a subscriber raising after a kill of the Thread running Sandbox#eval with gvl: :#{gvl} " \
                   "must leave a warning carrying its error"
    end

    # @behavior OB-109
    define_method(:"test_a_kill_of_the_thread_running_a_run_reaches_the_subscribers_under_#{gvl}") do
      assert_equal "1 true aborted=fatal", run_ruby(KILL_INTO_A_SUBSCRIBER, gvl.to_s),
                   "a kill of the Thread running Sandbox#eval with gvl: :#{gvl}, whose guest computes without " \
                   "end, must hand the subscriber nil and a root exit marked aborted: \"fatal\""
    end
  end
end
