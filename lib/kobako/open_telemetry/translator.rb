# frozen_string_literal: true

module Kobako
  module OpenTelemetry
    # Turns one run's Events into spans. This is the one place kobako's
    # trace meets OpenTelemetry's model, and Conventions holds its words:
    #
    #   an entry and its exit        a span, timed from the run's started_at
    #   an entry's payload           attributes the span starts with
    #   an exit's payload            attributes set as the span ends
    #   an instant                   an event on the span it stands under, one
    #                                for all alike there, at the first's time
    #                                with their "kobako.count"
    #   a short callback             a count and a total on the span around it,
    #                                as Compression tells
    #   exception: [class, message]  Status error, an "exception" event, and
    #                                the class as "error.type"
    #   the run's usage              "kobako.usage.<field>" on the root span
    #   dropped_events               "kobako.dropped_events" on the root span
    #   a process's exit status      "process.exit.code" on the root span, and a
    #                                Status error when it is not 0
    #   a run's content              "input.value" and "output.value", as
    #                                Content reads them
    #
    # A guest span is the guest's own, so it stands under the tracer
    # "kobako.guest" and no label passes for kobako's.
    #
    # A throw, or a kill of the run's +Thread+, leaves its root exit marked
    # +aborted+ and its status unset, as OpenTelemetry's +in_span+ leaves a
    # span a throw or a kill passes through.
    class Translator # :nodoc:
      def initialize(tracer, guest_tracer, execution, context, url_sanitizer)
        @tracer = tracer
        @guest_tracer = guest_tracer
        @url_sanitizer = url_sanitizer
        @execution = execution
        @events = execution.events # : Array[Kobako::Event]
        @origin = execution.started_at # : Time
        @context = context
        @spans = {} # : Hash[Integer, untyped]
        @compression = Compression.new(@events)
        @instant_counts = @events.select { |event| event.phase == :instant }.map { |event| instant_key_of(event) }.tally
      end

      def translate
        @events.each do |event|
          next if @compression.compressed?(event.id)

          case event.phase
          when :entry then start(event)
          when :exit then finish(event)
          when :instant then add_instant(event)
          end
        end
      end

      private

      def start(event)
        parent = @spans[@compression.parent_id_of(event)]
        context = parent ? ::OpenTelemetry::Trace.context_with_span(parent, parent_context: @context) : @context
        tracer = event.name == Conventions::INSTRUMENT_SPAN ? @guest_tracer : @tracer
        span = tracer.start_span(Conventions.name_of(event), with_parent: context, start_timestamp: time_of(event),
                                                             kind: Conventions.kind_of(event),
                                                             attributes: entry_attributes_of(event))
        annotate_root(span) unless event.parent_id
        @spans[event.id] = span
      end

      def finish(event)
        span = @spans.delete(event.id)
        span.add_attributes(exit_attributes_of(event).merge(@compression.attributes_of(event.id)))
        fail_with(span, event)
        span.finish(end_timestamp: time_of(event))
      end

      # The first of the instants alike on a span stands for them all, since an
      # OpenTelemetry event takes no change once it is added.
      def add_instant(event)
        count = @instant_counts.delete(instant_key_of(event))
        return unless count

        attributes = Conventions.prefix(event.payload.merge(count:))
        @spans.fetch(@compression.parent_id_of(event)).add_event(event.name, attributes:, timestamp: time_of(event))
      end

      def instant_key_of(event) = [@compression.parent_id_of(event), event.name, event.payload]

      # What a span starts with: its entry in the conventions' words, and the
      # content it carried as its input.
      def entry_attributes_of(event)
        bare, content = Content.split(event, Content::ENTRY_KEYS)
        Conventions.entry_attributes_of(bare, @url_sanitizer).merge(Content.input_of(content))
      end

      # A process answers its exit status, which "process.exit.code" already
      # shows, so its output is what it printed.
      def exit_attributes_of(event)
        bare, content = Content.split(event, Content::EXIT_KEYS)
        content.delete(:result) if bare.name == Conventions::ROOT_SPAN && Conventions.exit_code_of(@execution)
        Conventions.exit_attributes_of(bare).merge(Content.output_of(content))
      end

      # A span failed by an exception, or by a status its conventions read
      # as one, which names itself and so takes no description. The SDK's
      # +record_exception+ stamps the event with the time it is called, so
      # the event is built here to carry the time the run failed.
      def fail_with(span, event)
        type, message = event.payload[:exception]
        if type
          span.add_event("exception", attributes: { "exception.type" => type, "exception.message" => message },
                                      timestamp: time_of(event))
        else
          return unless (type = Conventions.error_status_of(event, @execution))
        end
        span.status = ::OpenTelemetry::Trace::Status.error(message.to_s)
        span.set_attribute("error.type", type)
      end

      def annotate_root(span)
        attributes("kobako.usage", @execution.usage.to_h).each { |key, value| span.set_attribute(key, value) }
        span.set_attribute("kobako.dropped_events", @execution.dropped_events)
        code = Conventions.exit_code_of(@execution)
        span.set_attribute("process.exit.code", code) if code
      end

      # An attribute holds a scalar alone, so each nested Hash, as the usage's
      # delays, spreads into one dotted key per value.
      def attributes(prefix, values)
        values.each_with_object([]) do |(key, value), spread|
          name = "#{prefix}.#{key}"
          value.is_a?(Hash) ? spread.concat(attributes(name, value)) : spread << [name, value]
        end
      end

      def time_of(event) = @origin + event.time
    end
  end
end
