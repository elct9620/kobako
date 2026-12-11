# frozen_string_literal: true

require_relative "capture"
require_relative "event"
require_relative "usage"

module Kobako
  # The record of one Sandbox#eval, Sandbox#run, or Sandbox#open: the guest's
  # #value, its output, and its #usage. A failed run raises instead, and the
  # error carries the same record on +execution+, where #value is +nil+.
  #
  # #failed? tells the two apart when both #value are +nil+: a script whose
  # last expression was +nil+ versus one that failed.
  class Execution
    # The Sandbox method that ran it: +:eval+, +:run+, or +:open+, so a
    # subscriber reads #value as what that method answers, as a process's
    # exit status.
    attr_reader :verb

    # The guest value the run produced; +nil+ on a failed run.
    attr_reader :value

    # What the run spent against its caps, as a Usage.
    attr_reader :usage

    # +outcome+ is the run's value and whether it failed, and +captures+ its
    # stdout and stderr Capture, each in that order.
    def initialize(verb:, outcome:, usage:, captures:, trace: nil) # :nodoc:
      @verb = verb
      @value, @failed = outcome
      @usage = usage
      @stdout_capture, @stderr_capture = captures
      @trace = trace
      freeze
    end

    # The run's Events, oldest first, as a frozen Array; +nil+ for a run its
    # Sandbox's +sample_rate+ left out, which records nothing.
    def events = @trace&.events

    # How many events the run could not keep: each entry past its trace's
    # room, counted once for it and its exit, and each guest exit the trace
    # refused. A span kept without some fields says so on its own exit;
    # +nil+ for a run left out of the sample.
    def dropped_events = @trace&.dropped_events

    # The wall-clock Time each Event#time counts from; +nil+ for a run left
    # out of the sample.
    def started_at = @trace&.started_at

    # Whether the run failed: +false+ on the Execution #eval or #run returned
    # or a ProcessStatus carries, +true+ on the one a raised error carries. A
    # subscriber also reads +true+ for a run a callback ended by raising or
    # throwing, though a throw hands it no error.
    def failed? = @failed

    # What the guest wrote to stdout, up to +stdout_limit+ bytes: a UTF-8
    # String, or a binary one when the bytes are not valid UTF-8. The text
    # carries no sign it was cut; #stdout_truncated? says so. +nil+ for a
    # stdout Sandbox#open piped to the host app, which captured nothing.
    def stdout = @stdout_capture&.bytes

    # What the guest wrote to stderr; see #stdout.
    def stderr = @stderr_capture&.bytes

    # Whether stdout reached +stdout_limit+; never for a piped one.
    def stdout_truncated? = @stdout_capture&.truncated? || false

    # Whether stderr reached +stderr_limit+; never for a piped one.
    def stderr_truncated? = @stderr_capture&.truncated? || false
  end
end
