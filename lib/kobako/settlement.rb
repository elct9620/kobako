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
    # +verb+ is the Sandbox method that ran it, as +:eval+. +piped_outputs+
    # names the outputs the host app read through a pipe, which hold no
    # capture.
    def initialize(snapshot, trace, handles, verb, piped_outputs: [])
      @snapshot = snapshot
      @verb = verb
      @handles = handles
      @usage = Usage.new(wall_time: snapshot.wall_time, memory_peak: snapshot.memory_peak,
                         cpu_time: snapshot.cpu_time, delays: snapshot.delays)
      @captures = captures_of(snapshot, %i[out err] - piped_outputs)
      @trace = trace
    end

    # Every TrapError leaving an invocation names the verb that ran it; the
    # cap subclasses keep their identity through the rebuild. The rebuild is
    # the same failure reworded, so its cause is what the host app was
    # handling: once a rescue here has taken +err+, that is +err+'s own cause.
    # A trap a host exception caused names that one, as +cause+.
    def self.raise_with_verb(err, verb, execution = nil, cause: nil)
      prefixed = err.class.new("Sandbox##{verb} failed: #{err.message}")
      prefixed.with_execution(execution) if execution
      handling = $! # rubocop:disable Style/SpecialGlobalVars -- English has no stdlib RBS
      raise prefixed, cause: cause || (err.equal?(handling) ? err.cause : handling)
    end

    # The Execution the run settles into, or the error raised carrying it.
    # +cause+ is the host exception behind a trap one caused.
    def settle(entrypoint, cause)
      status = @snapshot.exit_status
      return settle_exit(status) if status

      trap = @snapshot.trap_error
      return settle_outcome(entrypoint) unless trap

      Settlement.raise_with_verb(trap, @verb, execution(nil, failed: true), cause:)
    end

    # +failed+ keeps a +nil+ value from a successful run apart from a failed
    # run.
    def execution(value, failed:)
      Execution.new(verb: @verb, outcome: [value, failed], usage: @usage, captures: @captures, trace: @trace)
    end

    private

    # The stdout and stderr Capture of the outputs in +captured+, +nil+ for
    # each the host app piped.
    def captures_of(snapshot, captured)
      [
        (Capture.new(bytes: snapshot.stdout, truncated: snapshot.stdout_truncated?) if captured.include?(:out)),
        (Capture.new(bytes: snapshot.stderr, truncated: snapshot.stderr_truncated?) if captured.include?(:err))
      ]
    end

    # A guest that ended its own process ends the run with its status, unless
    # the runtime fails the verb for it, as it does one that answers a value.
    def settle_exit(status)
      failure = @snapshot.exit_failure
      return execution(status, failed: false) unless failure

      raise ExitError.new("Sandbox##{@verb} failed: #{failure}", status:)
                     .with_execution(execution(nil, failed: true))
    end

    # The settle sits in the rescue so a panic or a value the wire cannot
    # carry attaches this run's +Execution+, just like a trap does.
    # +entrypoint+ is known to the host and never carried by the wire, so an
    # unresolved one names itself on the error it raises. The runtime closed
    # the root with a panic already, but could not know that the host would
    # refuse a value.
    def settle_outcome(entrypoint)
      payload, panic = @snapshot.outcome
      value, carried = Codec.track_handles { Outcome.reify(payload, panic, entrypoint:) }
      value = Codec::HandleWalk.deep_restore(value, @handles) if carried
      execution(value, failed: false)
    rescue Kobako::SandboxError, Kobako::ServiceError => e
      @trace = @trace&.with_root_exception(e.class.to_s, e.message) unless panic
      raise e.with_execution(execution(nil, failed: true))
    end
  end
end
