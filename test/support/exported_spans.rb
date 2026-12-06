# frozen_string_literal: true

# The spans a Kobako::OpenTelemetry::Subscriber exports, kept in memory for
# a test to read. A test including it requires "opentelemetry/sdk" itself.
module ExportedSpans
  # A tracer provider, built with +options+, exporting each span it finishes
  # to +@exporter+.
  def exporting_provider(**options)
    @exporter = OpenTelemetry::SDK::Trace::Export::InMemorySpanExporter.new
    OpenTelemetry::SDK::Trace::TracerProvider.new(**options).tap do |provider|
      provider.add_span_processor(OpenTelemetry::SDK::Trace::Export::SimpleSpanProcessor.new(@exporter))
    end
  end

  # The span named +name+ that +execution+'s record becomes through
  # +@subscriber+.
  def span_of(execution, name)
    @subscriber.emit(execution, nil)
    @exporter.finished_spans.find { |span| span.name == name }
  end
end
