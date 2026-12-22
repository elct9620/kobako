# frozen_string_literal: true

module Kobako
  # How a process Sandbox#open ran ended, as Process::Status tells how a
  # child ended: its exit status, and the Execution of its run, whose +value+
  # is the same status. A run that trapped or panicked raises instead, so a
  # status always means the script itself ended. It answers Process::Status's
  # +exitstatus+ and +success?+ alone: no signal ends a guest, and a guest has
  # no pid.
  class ProcessStatus
    # The status the script ended with: 0 when it ran to its end, the status
    # its +exit+ or +exit!+ gave, 1 when an exception escaped it or an
    # argument was wrong, and 2 when it named no program. A command, a guest
    # binary that is a program of its own, gives its own status.
    attr_reader :exitstatus

    # The Execution of the run, whose stdout and stderr are +nil+ for a
    # stream the host app piped.
    attr_reader :execution

    def initialize(execution) # :nodoc:
      @exitstatus = execution.value
      @execution = execution
      freeze
    end

    # Whether the script ended with status 0.
    def success? = @exitstatus.zero?
  end
end
