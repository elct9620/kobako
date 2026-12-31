# frozen_string_literal: true

module Kobako
  # The Thread Sandbox#open answers as its waiter. A run's failure stays on
  # the waiter and raises from #join and #value alone, so
  # Thread.abort_on_exception never carries it to the host app's main Thread,
  # as Process.detach's Process::Waiter never takes it down. So #status
  # answers +false+ once the run ended, a failed one included.
  class ProcessWaiter < Thread # :nodoc:
    def initialize
      super do
        yield
      rescue Exception => e # rubocop:disable Lint/RescueException
        @failure = e
        nil
      end
    end

    def join(*limit)
      thread = super
      failure = @failure
      Kernel.raise(failure) if thread && failure

      thread
    end

    def value
      join
      super
    end
  end
end
