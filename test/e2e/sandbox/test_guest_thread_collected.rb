# frozen_string_literal: true

require "test_helper"

# E2E — a Fiber left suspended as its run waits for a guest thread, and then
# collected. Its run never returns to give its place up, so the collector's
# freeing it does.
class TestE2EGuestThreadCollected < Minitest::Test
  include E2eGuestHelper
  include GuestThreadsChild

  # A scheduler that suspends a Fiber at its first wait and never resumes it.
  # The Fiber waits behind a Thread's run, on a Thread that then ends, and is
  # collected. The count of runs each fill stands shows whether a thread was
  # lost to it. The wait reaches the scheduler as a wait on a descriptor, or
  # on Windows as a blocking operation it is offered.
  COLLECTED_CHILD = <<~RUBY
    class Abandons
      def fiber(&) = Fiber.new(blocking: false, &).tap(&:resume)
      def io_wait(*) = Fiber.yield
      def blocking_operation_wait(*) = Fiber.yield
      def kernel_sleep(*) = Fiber.yield
      def block(*) = Fiber.yield
      def unblock(*) = nil
      def fiber_interrupt(*) = nil
      def close = nil
    end

    sandbox = Kobako::Sandbox.new(wasm_path: WASM, gvl: :release)
    standing = HoldsRuns.new(sandbox)
    waiter = standing.fill
    Thread.new do
      Fiber.set_scheduler(Abandons.new)
      Fiber.schedule { sandbox.eval("1") }
    end.join
    behind = sandbox.stat(:waiting_runs)
    20.times do
      break if sandbox.stat(:waiting_runs) == 1

      GC.start(full_mark: true, immediate_sweep: true)
    end
    collected = sandbox.stat(:waiting_runs)
    kept = standing.threads.size
    standing.release_all(more: 1)
    (standing.threads + [waiter]).each(&:join)
    again = HoldsRuns.new(Kobako::Sandbox.new(wasm_path: WASM, gvl: :release))
    last = again.fill
    again.release_all(more: 1)
    (again.threads + [last]).each(&:join)
    print [behind, collected, again.threads.size == kept].inspect
  RUBY

  # @behavior S-293
  def test_a_fiber_collected_as_it_waits_for_a_guest_thread_gives_its_place_up
    assert_equal "[2, 1, true]", run_guest_threads_child(COLLECTED_CHILD),
                 "a Fiber suspended as its Sandbox#eval waits for a guest thread, on a Thread that ended, must " \
                 "leave Sandbox#stat(:waiting_runs) at the one run still waiting once collected, and later runs " \
                 "must stand on as many guest threads as before"
  end
end
