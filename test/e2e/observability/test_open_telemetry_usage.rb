# frozen_string_literal: true

require "test_helper"
require "opentelemetry/sdk"

# E2E — the usage the OpenTelemetry subscriber puts on a run's root span,
# each field an attribute of its own, as an attribute holds a scalar alone.
class TestObservabilityOpenTelemetryUsage < Minitest::Test
  include E2eGuestHelper

  DELAY = "kobako.usage.delays."

  def setup
    @exporter = OpenTelemetry::SDK::Trace::Export::InMemorySpanExporter.new
    provider = OpenTelemetry::SDK::Trace::TracerProvider.new
    provider.add_span_processor(OpenTelemetry::SDK::Trace::Export::SimpleSpanProcessor.new(@exporter))
    subscriber = Kobako::OpenTelemetry::Subscriber.new(tracer_provider: provider)
    @usage = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, subscribers: [subscriber])
                            .eval("1 + 1").usage
  end

  def root = @exporter.finished_spans.find { |span| span.name == "sandbox:invocation" }.attributes

  # @behavior OB-030
  def test_the_root_span_carries_the_runs_usage_and_drop_count
    assert_equal({ "kobako.usage.wall_time" => @usage.wall_time, "kobako.usage.memory_peak" => @usage.memory_peak,
                   "kobako.usage.cpu_time" => @usage.cpu_time, "kobako.dropped_events" => 0 },
                 root.reject { |key, _| key.start_with?(DELAY) },
                 "the root span must carry the Execution's usage in seconds and bytes, and its drop count")
  end

  # @behavior OB-042
  def test_the_root_span_carries_each_delay_as_its_count_and_its_total
    expected = @usage.delays.each_with_object({}) do |(resource, delay), attributes|
      delay.each { |field, value| attributes["#{DELAY}#{resource}.#{field}"] = value }
    end

    assert_equal expected, root.select { |key, _| key.start_with?(DELAY) },
                 "the root span must carry each delay of the Execution's usage as its own count and total attributes"
  end
end
