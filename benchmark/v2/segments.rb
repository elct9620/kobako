# frozen_string_literal: true

module Kobako
  module Bench
    module V2
      # The coarse segments of one sampled run, in seconds: preparing the
      # run, the guest, the top-level Service calls, the waits its usage
      # counts, and the Ruby callbacks a Filesystem or a policy answers. A run
      # whose record dropped events keeps only its wait, read as the time it
      # was off the CPU.
      module Segments
        CALLBACKS = %w[filesystem:call mount:policy network:policy network:credential].freeze

        module_function

        def of(execution)
          return { "wait" => off_cpu(execution.usage) } unless execution.events_dropped.zero?

          spans = spans(execution.events)
          {
            "setup" => named(spans, "sandbox:setup"),
            "guest" => named(spans, "sandbox:guest"),
            "service" => total(spans) { |span| top_level_service?(span, spans) },
            "wait" => waits(execution.usage),
            "callback" => total(spans) { |span| CALLBACKS.include?(span[:name]) }
          }
        end

        def named(spans, name) = total(spans) { |span| span[:name] == name }

        # Each closed span by id, with its name, parent, and duration.
        def spans(events)
          events.each_with_object({}) do |event, spans|
            if event.phase == :entry
              spans[event.id] = { name: event.name, parent: event.parent_id, start: event.time }
            else
              spans[event.id][:duration] = event.time - spans[event.id][:start]
            end
          end
        end

        def total(spans, &)
          spans.each_value.select(&).sum(0.0) { |span| span.fetch(:duration, 0.0) }
        end

        def top_level_service?(span, spans)
          return false unless span[:name] == "service:call"

          parent = spans[span[:parent]]
          parent = spans[parent[:parent]] while parent && parent[:name] != "service:call"
          parent.nil?
        end

        def waits(usage) = usage.delays.sum { |_, delay| delay[:total] }

        def off_cpu(usage) = usage.wall_time - usage.cpu_time
      end
    end
  end
end
