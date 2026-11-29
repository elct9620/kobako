# frozen_string_literal: true

# Where a sampled run's record goes, at the Orchestration tier with the
# Sandbox that hands it over.
module Kobako
  # The subscribers a sampled run's record reaches, and the share of runs a
  # Sandbox records, for every Sandbox that names none of its own. A
  # subscriber is any object answering <tt>emit(execution, error)</tt>,
  # called in the caller's Ruby frame once each sampled run ends: +error+ is
  # what the run raised, or +nil+.
  class Subscribers # :nodoc:
    @list = [] # : Array[Kobako::Subscribers::subscriber]
    @list.freeze
    @sample_rate = 1.0

    class << self
      attr_reader :list, :sample_rate

      def add(subscriber)
        @list = [*@list, subscriber].freeze
      end

      def sample_rate=(rate)
        @sample_rate = validate_rate(rate, "sample_rate")
      end

      def validate_rate(rate, name)
        unless rate.is_a?(Integer) || rate.is_a?(Float)
          raise TypeError,
                "#{name} must be an Integer or Float, got #{rate.class}"
        end
        raise ArgumentError, "#{name} must be between 0 and 1, got #{rate}" unless rate.between?(0, 1)

        rate.to_f
      end

      # Hand the Execution the block settles into, or the error carrying it,
      # to +subscribers+, +nil+ for a run left out of the sample. A
      # subscriber failing leaves the run's own error raised, with that
      # failure as its cause, and is raised itself after a run that
      # succeeded.
      def observe(subscribers)
        execution = yield
      rescue Kobako::TrapError, Kobako::SandboxError, Kobako::ServiceError => e
        failed = notify(subscribers, e.execution, e)
        raise e, cause: failed if failed

        raise
      else
        failed = notify(subscribers, execution, nil)
        raise failed if failed

        execution
      end

      # Hand +subscribers+ the Execution of a run +held+ ended, the Host
      # App's exception, or +nil+ for a +throw+, before it is raised again.
      # A subscriber failing becomes +held+'s cause; a +throw+ carries no
      # cause, so a warning says so instead.
      def emit_held(subscribers, execution, held)
        failed = notify(subscribers, execution, held)
        return unless failed
        raise held, cause: failed if held

        Warning.warn("kobako: a subscriber raised while a throw left the run: #{failed.class}: #{failed.message}\n")
      end

      private

      # Each subscriber is called whatever the ones before it raised; the
      # first failure is answered.
      def notify(subscribers, execution, error)
        return if subscribers.nil?

        subscribers.filter_map do |subscriber|
          subscriber.emit(execution, error)
          nil
        rescue Exception => e # rubocop:disable Lint/RescueException
          e
        end.first
      end
    end
  end

  # A Sandbox's own +sample_rate+ and +subscribers+, each +nil+ to take the
  # process's as they stand at each run.
  class Sampling # :nodoc:
    def initialize(rate, subscribers)
      @rate = rate && Subscribers.validate_rate(rate, "sample_rate")
      @subscribers = subscribers&.dup&.freeze
    end

    # Who one run's record reaches, or +nil+ for a run left out of the
    # sample, decided once for the whole run.
    def draw
      return unless Random.rand < (@rate || Subscribers.sample_rate)

      @subscribers || Subscribers.list
    end
  end

  # Add +subscriber+ for every Sandbox built without its own +subscribers+.
  # Returns +subscriber+.
  def self.subscribe(subscriber)
    Subscribers.add(subscriber)
    subscriber
  end

  # The share of runs, from 0 to 1, a Sandbox built without its own
  # +sample_rate+ records; 1.0 unless set.
  def self.sample_rate
    Subscribers.sample_rate
  end

  # Set the share of runs a Sandbox built without its own +sample_rate+
  # records. Raises TypeError for a rate that is no Integer or Float and
  # ArgumentError for one outside 0 to 1.
  def self.sample_rate=(rate)
    Subscribers.sample_rate = rate
  end
end
