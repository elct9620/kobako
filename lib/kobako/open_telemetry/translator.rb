# frozen_string_literal: true

module Kobako
  module OpenTelemetry
    # Turns one run's Events into spans. This is the one place kobako's words
    # meet OpenTelemetry's:
    #
    #   an entry and its exit        a span, timed from the run's started_at
    #   exception: [class, message]  Status error and an "exception" event
    #   any other exit payload key   a "kobako.<key>" attribute
    #   the run's usage              "kobako.usage.<field>" on the root span
    #   events_dropped               "kobako.events_dropped" on the root span
    #
    # A throw leaves its root exit marked +aborted+ and its status unset, as
    # OpenTelemetry's +in_span+ leaves a span a throw passes through.
    class Translator # :nodoc:
      def initialize(tracer, execution, context)
        @tracer = tracer
        @execution = execution
        @events = execution.events # : Array[Kobako::Event]
        @origin = execution.started_at # : Time
        @context = context
        @spans = {} # : Hash[Integer, untyped]
      end

      def translate
        @events.each do |event|
          event.phase == :entry ? start(event) : finish(event)
        end
      end

      private

      def start(event)
        parent = @spans[event.parent_id]
        context = parent ? ::OpenTelemetry::Trace.context_with_span(parent, parent_context: @context) : @context
        span = @tracer.start_span(event.name, with_parent: context, start_timestamp: at(event), kind: :internal)
        annotate_root(span) unless event.parent_id
        @spans[event.id] = span
      end

      def finish(event)
        span = @spans.delete(event.id)
        event.payload.each do |key, value|
          key == :exception ? fail_with(span, value, at(event)) : span.set_attribute("kobako.#{key}", value)
        end
        span.finish(end_timestamp: at(event))
      end

      # The SDK's +record_exception+ stamps the event with the time it is
      # called, so the event is built here to carry the time the run failed.
      def fail_with(span, exception, time)
        type, message = exception
        span.status = ::OpenTelemetry::Trace::Status.error(message)
        span.add_event("exception", attributes: { "exception.type" => type, "exception.message" => message },
                                    timestamp: time)
      end

      def annotate_root(span)
        attributes("kobako.usage", @execution.usage.to_h).each { |key, value| span.set_attribute(key, value) }
        span.set_attribute("kobako.events_dropped", @execution.events_dropped)
      end

      # An attribute holds a scalar alone, so each nested Hash, as the usage's
      # delays, spreads into one dotted key per value.
      def attributes(prefix, values)
        values.each_with_object([]) do |(key, value), spread|
          name = "#{prefix}.#{key}"
          value.is_a?(Hash) ? spread.concat(attributes(name, value)) : spread << [name, value]
        end
      end

      def at(event) = @origin + event.time
    end
  end
end
