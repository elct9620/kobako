# frozen_string_literal: true

module Kobako
  # One point a sampled run recorded: the +:entry+ or the +:exit+ of a span
  # named +name+, such as <tt>"sandbox:guest"</tt>. An entry and its exit
  # share +id+; only an entry names its +parent_id+, +nil+ for the run's
  # root. +time+ is Float seconds since the run's +started_at+. +payload+ is
  # a frozen Hash: an exit carries <tt>exception: [class, message]</tt> for a
  # failure, <tt>forced: true</tt> for a span the run ended before it closed,
  # and <tt>aborted: "throw"</tt> for a run a +throw+ left.
  class Event < Data.define(:name, :phase, :id, :parent_id, :time, :payload)
  end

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

    def dropped = @trace.dropped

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
