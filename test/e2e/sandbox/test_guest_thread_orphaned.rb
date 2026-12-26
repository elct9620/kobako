# frozen_string_literal: true

require "test_helper"

# E2E — runs whose Fibers never go on, holding every guest thread. Ruby's own
# collections are disabled in the child, so none gives a thread back.
class TestE2EGuestThreadOrphaned < Minitest::Test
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
    suspending.bind("Host::Each", ->(&block) { block.call })
    Thread.new { 2.times { Fiber.new { suspending.eval(ARGV.fetch(0)) }.resume } }.join
    run = Thread.new { waiting.eval("6 * 7").value }
    print(run.join(20) ? run.value : :unanswered)
  RUBY

  # @behavior S-330
  def test_a_run_answers_after_fibers_of_an_ended_thread_kept_every_guest_thread
    ["Host::Suspend.call", "Host::Each.call { Host::Suspend.call }"].each do |script|
      assert_equal "42", run_guest_threads_child(SUSPENDS + ON_A_THREAD_THAT_ENDED, script),
                   "Sandbox#eval must answer after two Fibers running #{script.inspect}, suspended in its Service " \
                   "on a Thread that ended, kept both guest threads, as Ruby resumes neither on another Thread"
    end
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

  # Two runs queue behind the two standing ones, whose threads they are then
  # handed.
  QUEUED = (NEVER_RESUMES + <<~RUBY).freeze
    Kobako.max_guest_threads = 2
    GC.disable
    go = Queue.new
    arrived = Queue.new
    sandbox = Kobako::Sandbox.new(wasm_path: WASM, gvl: :release).bind("Host::Stand", -> { arrived << 1; go.pop })
    standing = Array.new(2) { Thread.new { sandbox.eval("Host::Stand.call") } }
    2.times { arrived.pop }
    2.times { leave_waiting(sandbox) }
    queued = sandbox.stat(:waiting_runs)
    2.times { go << 1 }
    standing.each(&:join)
    run = Thread.new { sandbox.eval("6 * 7").value }
    print [queued, run.join(20) ? run.value : :unanswered].inspect
  RUBY

  # @behavior S-333
  def test_a_run_answers_after_runs_queued_on_ended_threads_were_handed_every_guest_thread
    assert_equal "[2, 42]", run_guest_threads_child(QUEUED),
                 "Sandbox#eval must answer after both guest threads went to runs that had queued for them on Fibers " \
                 "whose Threads ended, before Ruby collects those Fibers"
  end

  # Ruby runs the finalizers left as the process exits, once its main Thread
  # is no longer listed. The Fiber stays reachable, so its run keeps a thread.
  AT_EXIT = (SUSPENDS + <<~RUBY).freeze
    kept = Fiber.new { suspending.eval("Host::Suspend.call") }
    kept.resume
    outer = Kobako::Sandbox.new(wasm_path: WASM)
    outer.bind("Host::Nested", lambda do
      waiting.eval("1").value
    rescue Kobako::TrapError => e
      e.message[/no guest thread is free/]
    end)
    KEPT = Object.new
    ObjectSpace.define_finalizer(KEPT, ->(_id) { $stdout.syswrite(outer.eval("[Host::Nested.call, :went_on]").value.inspect) })
  RUBY

  # @behavior S-331
  def test_a_run_from_a_finalizer_at_exit_leaves_the_run_it_stands_in_alone
    assert_equal '["no guest thread is free", :went_on]', run_guest_threads_child(AT_EXIT),
                 "as the process exits, a Sandbox#eval a finalizer makes must answer though a Sandbox#eval its " \
                 "Service makes finds no guest thread free and raises, and the process must exit cleanly"
  end
end
