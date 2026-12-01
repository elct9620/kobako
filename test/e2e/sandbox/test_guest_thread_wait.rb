# frozen_string_literal: true

require "test_helper"

# E2E — what a run's wait for a guest thread is to its Host App: outside the
# run's timeout, ended by an interrupt, and a wait a Fiber scheduler takes.
class TestE2EGuestThreadWait < Minitest::Test
  include E2eGuestHelper
  include GuestThreadsChild

  # A run with a short timeout waits for a guest thread three times as long.
  TIMEOUT_CHILD = <<~RUBY
    standing = Standing.new(Kobako::Sandbox.new(wasm_path: WASM, gvl: :release))
    waiter = standing.fill
    timed = Kobako::Sandbox.new(wasm_path: WASM, timeout: 0.2)
    late = Thread.new { timed.eval("1 + 1").value }
    sleep 0.001 until timed.stat(:runs_waiting) == 1
    sleep 0.6
    standing.release_all(more: 1)
    print late.value.inspect
  RUBY

  # Fibers of one Thread sleep in a Service through the scheduler, one more
  # than the guest threads, so the last waits for a thread while only the
  # scheduler can let the others end.
  SCHEDULER_CHILD = <<~RUBY
    require "async"
    counted = Standing.new(Kobako::Sandbox.new(wasm_path: WASM, gvl: :release))
    waiter = counted.fill
    counted.release_all(more: 1)
    (counted.threads + [waiter]).each(&:join)
    sandbox = Kobako::Sandbox.new(wasm_path: WASM, gvl: :release, timeout: 30)
    sandbox.bind("Host::Nap", -> { sleep 0.3; 1 })
    runs = counted.threads.size + 1
    answers = Sync do |task|
      Array.new(runs) { task.async { sandbox.eval("Host::Nap.call").value } }.map(&:wait)
    end
    print [answers.size == runs, answers.uniq].inspect
  RUBY

  # A Thread waiting for a guest thread is raised into; one run then ends,
  # and a run started after takes the thread it left.
  INTERRUPT_CHILD = <<~RUBY
    sandbox = Kobako::Sandbox.new(wasm_path: WASM, gvl: ARGV.fetch(0).to_sym)
    standing = Standing.new(sandbox)
    waiter = standing.fill
    waiter.report_on_exception = false
    waiter.raise(RuntimeError, "stop")
    raised = begin
      waiter.value
    rescue RuntimeError => e
      e.message
    end
    waiting = sandbox.stat(:runs_waiting)
    standing.release
    after = Thread.new { sandbox.eval("1 + 1").value }.value
    standing.release_all
    standing.threads.each(&:join)
    print [raised, waiting, after].inspect
  RUBY

  # @behavior S-288
  def test_a_wait_for_a_guest_thread_is_no_part_of_a_runs_timeout
    assert_equal "2", run_guest_threads_child(TIMEOUT_CHILD),
                 "a Sandbox#eval(\"1 + 1\") with timeout: 0.2 that waited 0.6 seconds for a guest thread must " \
                 "answer 2 once it starts"
  end

  # @behavior S-291
  def test_a_fiber_waiting_for_a_guest_thread_lets_a_fiber_scheduler_run_other_fibers
    skip "a wait reaches a scheduler on Windows only through Async's worker pool" if Gem.win_platform?

    assert_equal "[true, [1]]", run_guest_threads_child(SCHEDULER_CHILD),
                 "Sandbox#eval runs with gvl: :release on Fibers of one Thread under Async, one more than the " \
                 "guest threads and each sleeping in a Service, must all answer"
  end

  # @behavior S-292
  def test_an_interrupt_ends_a_wait_for_a_guest_thread
    %w[hold release].each do |gvl|
      assert_equal '["stop", 0, 2]', run_guest_threads_child(INTERRUPT_CHILD, gvl),
                   "a Thread#raise into a Thread whose Sandbox#eval (gvl: #{gvl}) waits for a guest thread must " \
                   "raise there, leave no run waiting, and let a later Sandbox#eval(\"1 + 1\") answer 2"
    end
  end
end
