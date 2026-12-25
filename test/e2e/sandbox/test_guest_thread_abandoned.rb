# frozen_string_literal: true

require "test_helper"

# E2E — runs on Fibers a Service suspended and nothing refers to any more,
# holding every guest thread. The child's own collections are off, so only
# one kobako asks for gives a thread back.
class TestE2EGuestThreadAbandoned < Minitest::Test
  include E2eGuestHelper
  include GuestThreadsChild

  ABANDONS = <<~RUBY
    Kobako.max_guest_threads = 2
    GC.disable
    suspending = Kobako::Sandbox.new(wasm_path: WASM)
    suspending.bind("Host::Suspend", -> { Fiber.yield })
    ABANDON = -> { 2.times { Fiber.new { suspending.eval("Host::Suspend.call") }.resume } }
    waiting = Kobako::Sandbox.new(wasm_path: WASM)
  RUBY

  # A run that is never handed a thread would wait for good, so the script
  # stops waiting for it and says so.
  ON_ANOTHER_THREAD = <<~RUBY
    Thread.new(&ABANDON).join
    run = Thread.new { waiting.eval("6 * 7").value }
    print(run.join(20) ? run.value : :unanswered)
  RUBY

  # @behavior S-330
  def test_a_run_answers_after_fibers_of_an_ended_thread_kept_every_guest_thread
    assert_equal "42", run_guest_threads_child(ABANDONS + ON_ANOTHER_THREAD),
                 "Sandbox#eval must answer after two Fibers, suspended in a Service on a Thread that ended, kept " \
                 "both guest threads, as nothing refers to them any more"
  end

  # The Fibers were made in a frame that returned, and the calls after it
  # write over what it left on the stack.
  ON_THE_SAME_THREAD = <<~RUBY
    def write_over(depth) = depth.zero? ? 0 : [depth, write_over(depth - 1)].size
    ABANDON.call
    write_over(200)
    print waiting.eval("6 * 7").value
  RUBY

  # @behavior S-330
  def test_a_run_answers_after_fibers_of_its_own_thread_kept_every_guest_thread
    assert_equal "42", run_guest_threads_child(ABANDONS + ON_THE_SAME_THREAD),
                 "Sandbox#eval must answer, not raise Kobako::TrapError, after two Fibers of its own Thread, " \
                 "suspended in a Service, kept both guest threads, as nothing refers to them any more"
  end

  STILL_GOING_ON = <<~RUBY
    Kobako.max_guest_threads = 2
    GC.disable
    standing = HoldsRuns.new(Kobako::Sandbox.new(wasm_path: WASM))
    before = GC.stat(:major_gc_count)
    waiter = standing.fill
    collected = GC.stat(:major_gc_count) - before
    standing.release_all(more: 1)
    print [collected, (standing.threads + [waiter]).sum(&:value)].inspect
  RUBY

  # @behavior S-330
  def test_a_run_that_waits_behind_runs_going_on_collects_nothing
    assert_equal "[0, 3]", run_guest_threads_child(STILL_GOING_ON),
                 "a Sandbox#eval that waits for a guest thread behind two others standing in a Service must have " \
                 "Ruby collect nothing, as no Fiber of theirs is suspended, and all three must answer"
  end
end
