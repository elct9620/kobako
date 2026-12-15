# frozen_string_literal: true

require_relative "subscribers"

module Kobako
  # A Sandbox's own +sample_rate+ and +subscribers+, each +nil+ to take the
  # process's as they stand at each run.
  class Sampling # :nodoc:
    def initialize(rate, subscribers)
      @rate = rate && Subscribers.validate_rate(rate, "sample_rate")
      @subscribers = subscribers&.map { |subscriber| Subscribers.validate(subscriber) }&.freeze
    end

    # Who one run's trace reaches, or +nil+ for a run left out of the
    # sample, decided once for the whole run as it starts.
    def draw
      return unless Random.rand < (@rate || Subscribers.sample_rate)

      Subscribers.capture(@subscribers || Subscribers.list)
    end
  end
end
