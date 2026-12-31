# frozen_string_literal: true

# The spans a Kobako::OpenTelemetry::Subscriber exports, kept in memory for
# a test to read. A test including it requires "opentelemetry/sdk" itself.
module ExportedSpans
  # A sampler that keeps every span and what each one started with.
  class KeepsStarts
    attr_reader :start_attributes

    def initialize = @start_attributes = {}

    def should_sample?(name:, attributes:, **rest)
      @start_attributes[name] = attributes
      OpenTelemetry::SDK::Trace::Samplers::ALWAYS_ON.should_sample?(name:, attributes:, **rest)
    end

    def description = "KeepsStarts"
  end

  # The test's own in-memory exporter.
  def exporter
    @exporter ||= OpenTelemetry::SDK::Trace::Export::InMemorySpanExporter.new
  end

  # A tracer provider, built with +options+, exporting each span it finishes
  # to +exporter+.
  def exporting_provider(**options)
    OpenTelemetry::SDK::Trace::TracerProvider.new(**options).tap do |provider|
      provider.add_span_processor(OpenTelemetry::SDK::Trace::Export::SimpleSpanProcessor.new(exporter))
    end
  end

  # Export +execution+'s record through +@subscriber+, and answer the span
  # named +name+ it became.
  def export_span(execution, name)
    @subscriber.emit(execution, nil)
    exporter.finished_spans.find { |span| span.name == name }
  end
end
