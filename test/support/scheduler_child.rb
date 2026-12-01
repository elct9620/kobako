# frozen_string_literal: true

# A child process running under Async's Fiber scheduler, on every host.
#
# A scheduler belongs to the Thread that set it, so each case runs in a child.
# On Windows a run's wait reaches a scheduler only through
# +blocking_operation_wait+, which Async offers with its worker pool, and
# io-event builds that only where Ruby offers the hook's operations.
module SchedulerChild
  include ChildProcess

  # Ends a child whose Async has no worker pool before it runs anything.
  WORKER_POOL = <<~RUBY
    require "async"
    abort "no-worker-pool" unless defined?(IO::Event::WorkerPool)
  RUBY

  # What +script+ prints as a child under a scheduler that takes a run's
  # waits, run with +args+. Under CI a Windows host with no worker pool fails
  # rather than skips, so a green run there always witnessed the case.
  def run_under_a_scheduler(script, *)
    return run_ruby(script, *) unless Gem.win_platform?

    run_ruby(WORKER_POOL + script, *, env: { "ASYNC_SCHEDULER_WORKER_POOL" => "true" })
  rescue Minitest::Assertion => e
    raise unless e.message.include?("no-worker-pool")

    flunk "Async's worker pool is not built under CI, so no test here witnesses Windows" if ENV["CI"]
    skip "Async's worker pool needs a Ruby whose scheduler hook it can build on"
  end
end
