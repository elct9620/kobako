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
    # A guest span is the guest's own, so only what kobako writes on it takes
    # the prefix:
    #
    #   its label                    the span's name
    #   any key the guest set        an attribute of that name
    #   forced                       "kobako.forced"
    #   the tracer                   "kobako.guest", so no label passes for kobako's
    #
    # A throw leaves its root exit marked +aborted+ and its status unset, as
    # OpenTelemetry's +in_span+ leaves a span a throw passes through.
    class Translator # :nodoc:
      GUEST_SPAN = "guest:instrument"

      def initialize(tracer, guest_tracer, execution, context)
        @tracer = tracer
        @guest_tracer = guest_tracer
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
        tracer, name = event.name == GUEST_SPAN ? [@guest_tracer, event.payload[:label]] : [@tracer, event.name]
        span = tracer.start_span(name, with_parent: context, start_timestamp: at(event), kind: :internal)
        annotate_root(span) unless event.parent_id
        @spans[event.id] = span
      end

      def finish(event)
        span = @spans.delete(event.id)
        guest = event.name == GUEST_SPAN
        event.payload.each do |key, value|
          next fail_with(span, value, at(event)) if key == :exception
          next if value.nil?

          span.set_attribute(guest && key != :forced ? key.to_s : "kobako.#{key}", value)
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
