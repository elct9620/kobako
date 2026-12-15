# frozen_string_literal: true

require_relative "subscribers"

module Kobako
  # A Sandbox's own +sample_rate+, +subscribers+, and +trace_content+, each
  # +nil+ to take the process's as they stand at each run.
  class Sampling # :nodoc:
    def initialize(rate, subscribers, content)
      @rate = rate && Subscribers.validate_rate(rate, "sample_rate")
      @subscribers = subscribers&.map { |subscriber| Subscribers.validate(subscriber) }&.freeze
      @content = content.nil? ? nil : Subscribers.validate_switch(content, "trace_content")
    end

    # Who one run's trace reaches, or +nil+ for a run left out of the
    # sample, decided once for the whole run as it starts.
    def draw
      return unless Random.rand < (@rate || Subscribers.sample_rate)

      Subscribers.capture(@subscribers || Subscribers.list)
    end

    # Whether a recorded run keeps its content, read as it starts.
    def content?
      content = @content
      content.nil? ? Subscribers.trace_content : content
    end
  end
end
