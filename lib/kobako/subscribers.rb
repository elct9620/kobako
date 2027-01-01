# frozen_string_literal: true

# Where a sampled run's trace goes, at the Orchestration tier with the
# Sandbox that hands it over.
module Kobako
  # The subscribers a sampled run's trace reaches, and the share of runs a
  # Sandbox records, for every Sandbox that names none of its own. A
  # subscriber is any object answering <tt>emit(execution, error)</tt>,
  # called once each sampled run ends, in the caller's Ruby frame, or on the
  # waiter's Thread for a Sandbox#open: +error+ is what the run raised, or
  # +nil+.
  class Subscribers # :nodoc:
    # A subscriber with the context it captured as a run started.
    class WithContext < Data.define(:subscriber, :context)
      def emit(execution, error) = subscriber.emit(execution, error, context:)
    end

    @list = [] # : Array[Kobako::Subscribers::subscriber]
    @list.freeze
    @sample_rate = 1.0
    @trace_content = false

    class << self
      attr_reader :list, :sample_rate, :trace_content

      def add(subscriber)
        @list = [*@list, validate(subscriber)].freeze
      end

      def remove(subscriber)
        rest = @list.reject { |member| named_by?(member, subscriber) }
        removed = rest.size < @list.size
        @list = rest.freeze
        subscriber if removed
      end

      # Whether +member+ is +subscriber+ itself, or of it when it is a class.
      # A host app rarely holds a subscriber a dependency added, so it names
      # one by its class, as Rails's reporters take either.
      def named_by?(member, subscriber)
        subscriber.equal?(member) || (subscriber.is_a?(Module) && member.is_a?(subscriber))
      end

      def validate(subscriber)
        return subscriber if subscriber.respond_to?(:emit)

        raise ArgumentError, "a subscriber must answer emit, got #{subscriber.class}"
      end

      # +subscribers+ as one run hands them its record: each that answers
      # +capture_context+ is asked for it here, in the caller's frame as the
      # run starts, and gets it back as +emit+'s +context:+, wherever the run
      # ends.
      def capture(subscribers)
        subscribers.map do |subscriber|
          next subscriber unless subscriber.respond_to?(:capture_context)

          WithContext.new(subscriber, subscriber.capture_context)
        end
      end

      def sample_rate=(rate)
        @sample_rate = validate_rate(rate, "sample_rate")
      end

      def trace_content=(content)
        @trace_content = validate_switch(content, "trace_content")
      end

      def validate_switch(value, name)
        return value if [true, false].include?(value)

        raise TypeError, "#{name} must be true or false, got #{value.class}"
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
      # succeeded. The subscribers are called once the run's error is no
      # longer being handled, so a failure of theirs takes no cause from it.
      def observe(subscribers)
        outcome = begin
          yield
        rescue Kobako::TrapError, Kobako::SandboxError, Kobako::ServiceError => e
          e
        end
        return settle(subscribers, outcome) if outcome.is_a?(Kobako::Execution)

        failure = notify(subscribers, outcome.execution, outcome)
        raise outcome, cause: cause_of(outcome, failure)
      end

      def settle(subscribers, execution)
        failure = notify(subscribers, execution, nil)
        raise failure if failure

        execution
      end

      # Hand +subscribers+ the Execution of a run +exception+ ended, the host
      # app's exception, or +nil+ for a +throw+ or a killed +Thread+, before
      # it is raised again or goes on. A subscriber failing becomes
      # +exception+'s cause; a frozen one, or a run left without an
      # exception, takes no cause, so a warning says so instead.
      def emit_held(subscribers, execution, exception)
        failure = notify(subscribers, execution, exception)
        return unless failure
        return warn_of(failure, "while the run was left without an exception") unless exception
        return warn_of(failure, "after a frozen exception, which takes no cause") if exception.frozen?

        raise exception, cause: cause_of(exception, failure)
      end

      private

      # What +error+ is raised again with as its cause: the subscriber's
      # failure, or the cause it had where the failure already names +error+
      # as its own, since Ruby refuses a cause that leads back.
      def cause_of(error, failure)
        chain = failure
        chain = chain.cause while chain && !chain.equal?(error)
        chain ? error.cause : failure
      end

      # Each subscriber is called whatever error the ones before it raised;
      # the first failure is answered, and each later one is warned of, since
      # only one can reach the caller. What is no StandardError, as an
      # Interrupt, is the process's to hear and so passes at once.
      def notify(subscribers, execution, error)
        return if subscribers.nil?

        first, *rest = subscribers.filter_map do |subscriber|
          subscriber.emit(execution, error)
          nil
        rescue StandardError => e
          e
        end
        rest.each { |failure| warn_of(failure, "after another had") }
        first
      end

      def warn_of(failure, occasion)
        Warning.warn("kobako: a subscriber raised #{occasion}: #{failure.class}: #{failure.message}\n")
      end
    end
  end

  # Add +subscriber+ for every Sandbox built without its own +subscribers+.
  # Returns +subscriber+. Raises ArgumentError for one that answers no +emit+.
  def self.subscribe(subscriber)
    Subscribers.add(subscriber)
    subscriber
  end

  # Remove +subscriber+, an object Kobako.subscribe added, so no later run
  # reaches it; handed a class, remove every subscriber of it, as one a
  # dependency added. Returns +subscriber+, or +nil+ when nothing matched.
  def self.unsubscribe(subscriber)
    Subscribers.remove(subscriber)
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

  # Whether a Sandbox built without its own +trace_content+ keeps a recorded
  # run's content: each Service call's and yield's arguments and result, the
  # run's source or argv, its result, and its output. +false+ unless set.
  def self.trace_content
    Subscribers.trace_content
  end

  # Set whether a Sandbox built without its own +trace_content+ keeps a
  # recorded run's content. Raises TypeError for anything but +true+ or
  # +false+.
  def self.trace_content=(content)
    Subscribers.trace_content = content
  end
end
