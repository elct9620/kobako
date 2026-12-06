# frozen_string_literal: true

require_relative "capture"
require_relative "codec"
require_relative "errors"
require_relative "execution"
require_relative "outcome"
require_relative "usage"

module Kobako
  # What one finished run hands its caller: the Execution its Snapshot and
  # trace make, or the error carrying it. Every Snapshot carries usage and
  # captures, trap or not, so they stay readable after a rescued trap.
  class Settlement # :nodoc:
    def initialize(snapshot, trace, handles)
      @snapshot = snapshot
      @handles = handles
      @usage = Usage.new(wall_time: snapshot.wall_time, memory_peak: snapshot.memory_peak,
                         cpu_time: snapshot.cpu_time, delays: delays_of(snapshot))
      @captures = [Capture.new(bytes: snapshot.stdout, truncated: snapshot.stdout_truncated?),
                   Capture.new(bytes: snapshot.stderr, truncated: snapshot.stderr_truncated?)]
      @trace = trace
    end

    # Every TrapError leaving an invocation names the verb that ran it; the
    # cap subclasses keep their identity through the rebuild. The rebuild is
    # the same failure reworded, so its cause is what the Host App was
    # handling: once a rescue here has taken +err+, that is +err+'s own cause.
    def self.raise_with_verb(err, verb, execution = nil)
      prefixed = err.class.new("Sandbox##{verb} failed: #{err.message}")
      prefixed.with_execution(execution) if execution
      handling = $! # rubocop:disable Style/SpecialGlobalVars -- English has no stdlib RBS
      raise prefixed, cause: err.equal?(handling) ? err.cause : handling
    end

    # The Execution the run settles into, or the error raised carrying it.
    def settle(verb, entrypoint)
      trap = @snapshot.trap_error
      return settle_outcome(verb, entrypoint) unless trap

      Settlement.raise_with_verb(trap, verb, execution(nil, failed: true))
    end

    # +failed+ keeps a +nil+ value from a successful run apart from a failed
    # run.
    def execution(value, failed:)
      Execution.new(value: value, usage: @usage, captures: @captures, failed: failed, trace: @trace)
    end

    private

    # The Snapshot names each delay with its +[count, total]+; Usage reads
    # each as a frozen Hash.
    def delays_of(snapshot)
      snapshot.delays.to_h do |name, (count, total)|
        delay = { count: count, total: total }.freeze # : Kobako::Usage::delay
        [name.to_sym, delay]
      end.freeze
    end

    # The settle sits in the rescue so a wire-violation trap or a Panic both
    # attach this run's Execution, just like a guest-call trap does.
    # +entrypoint+ is known to the host and never carried by the wire, so an
    # unresolved one names itself on the error it raises.
    def settle_outcome(verb, entrypoint)
      payload, panic = @snapshot.outcome
      value, carried = Codec.track_handles { Outcome.reify(payload, panic, entrypoint: entrypoint) }
      value = Codec::HandleWalk.deep_restore(value, @handles) if carried
      execution(value, failed: false)
    rescue Kobako::TrapError => e
      Settlement.raise_with_verb(e, verb, execution(nil, failed: true))
    rescue Kobako::SandboxError, Kobako::ServiceError => e
      raise e.with_execution(execution(nil, failed: true))
    end
  end
end
