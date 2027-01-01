# frozen_string_literal: true

module Kobako
  module OpenTelemetry
    # Which of a run's spans OpenTelemetry gets as a count on the span around
    # them, as Elastic APM compresses short spans alike. A callback is asked
    # for each read or connect, so one span for each would bury what the
    # script did:
    #
    #   filesystem:call x 3   "kobako.filesystem.call.count" of 3, and
    #                         "kobako.filesystem.call.total" in seconds
    #
    # A callback that raised, refused, was forced to close, or was slow stays
    # a span, since each of those is worth a look. What stands under a
    # compressed span moves to the nearest span kept.
    class Compression # :nodoc:
      CALLBACK_SPANS = %w[egress:policy egress:headers egress:credential mount:policy filesystem:call
                          service:yield].freeze

      # The longest span compressed, in seconds: Elastic APM's default for
      # +span_compression_exact_match_max_duration+.
      MAX_DURATION = 0.05

      def initialize(events)
        entries, others = events.partition { |event| event.phase == :entry }
        @entries = entries.to_h { |entry| [entry.id, entry] }
        @durations = compressible_durations(others)
        @compressed_entries = entries.select { |entry| compressed?(entry.id) }
                                     .group_by { |entry| parent_id_of(entry) }
      end

      def compressed?(id) = @durations.key?(id)

      # The nearest kept span +event+ stands under.
      def parent_id_of(event)
        id = event.parent_id
        id = @entries.fetch(id).parent_id while @durations.key?(id)
        id
      end

      # The count and total of each callback compressed onto the span +id+.
      def attributes_of(id)
        @compressed_entries[id].to_a.group_by(&:name).flat_map do |name, entries|
          prefix = "kobako.#{name.tr(":", ".")}"
          total = entries.sum { |entry| @durations.fetch(entry.id) }
          [["#{prefix}.count", entries.size], ["#{prefix}.total", total]]
        end.to_h
      end

      private

      # How long each span to compress took, by its id.
      def compressible_durations(events)
        events.select { |event| compressible?(event) }.to_h { |exit| [exit.id, duration_of(exit)] }
      end

      def compressible?(event)
        CALLBACK_SPANS.include?(event.name) && succeeded?(event.payload) && duration_of(event) <= MAX_DURATION
      end

      def duration_of(exit) = exit.time - @entries.fetch(exit.id).time

      def succeeded?(payload) = !payload[:exception] && !payload[:forced] && payload[:allowed] != false
    end
  end
end
