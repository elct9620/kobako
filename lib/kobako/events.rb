# frozen_string_literal: true

require_relative "event"

module Kobako
  # A sampled run's record, read into Events the first time the Host App
  # asks for them.
  class Events # :nodoc:
    def initialize(trace)
      @trace = trace
    end

    def to_a
      @to_a ||= @trace.events.map do |event|
        name, phase, id, parent_id, time, payload = event
        Event.new(name: name.freeze, phase: phase, id: id, parent_id: parent_id, time: time,
                  payload: Events.deep_freeze(payload))
      end.freeze
    end

    def dropped_events = @trace.dropped_events

    def started_at
      @started_at ||= Time.at(@trace.started_at)
    end

    def self.deep_freeze(value)
      case value
      when Hash then value.transform_values { |inner| deep_freeze(inner) }.freeze
      when Array then value.map { |inner| deep_freeze(inner) }.freeze
      else value.freeze
      end
    end
  end
end
