# frozen_string_literal: true

require "test_helper"

# E2E — runs on Fibers a Service suspended, holding every guest thread. Ruby's
# own collections are disabled in the child, so none gives a thread back.
class TestE2EGuestThreadAbandoned < Minitest::Test
  include E2eGuestHelper
  include GuestThreadsChild

  SUSPENDS = <<~RUBY
    Kobako.max_guest_threads = 2
    GC.disable
    suspending = Kobako::Sandbox.new(wasm_path: WASM)
    suspending.bind("Host::Suspend", -> { Fiber.yield })
    waiting = Kobako::Sandbox.new(wasm_path: WASM)
  RUBY

  # A run that is never handed a thread would wait for good, so the script
  # stops waiting for it and says so.
  ON_A_THREAD_THAT_ENDED = <<~RUBY
    Thread.new { 2.times { Fiber.new { suspending.eval("Host::Suspend.call") }.resume } }.join
    run = Thread.new { waiting.eval("6 * 7").value }
    print(run.join(20) ? run.value : :unanswered)
  RUBY

  # @behavior S-330
  def test_a_run_answers_after_fibers_of_an_ended_thread_kept_every_guest_thread
    assert_equal "42", run_guest_threads_child(SUSPENDS + ON_A_THREAD_THAT_ENDED),
                 "Sandbox#eval must answer after two Fibers, suspended in a Service on a Thread that ended, kept " \
                 "both guest threads, as Ruby resumes neither on another Thread"
  end

  ON_THREADS_GOING_ON = <<~RUBY
    go = Queue.new
    arrived = Queue.new
    going_on = Array.new(2) do
      Thread.new do
        fiber = Fiber.new { suspending.eval("Host::Suspend.call; 1").value }
        fiber.resume
        arrived << 1
        go.pop
        fiber.resume
      end
    end
    2.times { arrived.pop }
    before = GC.stat(:major_gc_count)
    run = Thread.new { waiting.eval("6 * 7").value }
    ChildHandshake.wait_until("the run never waited") { waiting.stat(:waiting_runs) == 1 }
    collected = GC.stat(:major_gc_count) - before
    2.times { go << 1 }
    print [collected, going_on.map(&:value), run.value].inspect
  RUBY

  # @behavior S-330
  def test_a_run_waits_behind_suspended_fibers_that_go_on_and_collects_nothing
    assert_equal "[0, [1, 1], 42]", run_guest_threads_child(SUSPENDS + ON_THREADS_GOING_ON),
                 "a Sandbox#eval behind two Fibers suspended in a Service on Threads still running must have Ruby " \
                 "collect nothing, as that stops every Thread, and must answer once the Fibers go on and answer too"
  end
end
