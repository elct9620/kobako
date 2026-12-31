# frozen_string_literal: true

require "test_helper"

# E2E — runs started as the process exits, past the point where Ruby lists its
# main Thread no more. Ruby's own collections are disabled in the child, so
# none gives a guest thread back.
class TestE2ERunAtExit < Minitest::Test
  include E2eGuestHelper
  include SuspendedRunsChild

  # The Fiber stays reachable, so its run keeps a thread.
  NESTED_IN_A_FINALIZER = <<~RUBY
    fiber = Fiber.new { suspending.eval("Host::Suspend.call") }
    fiber.resume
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
  def test_a_run_from_a_finalizer_leaves_the_run_it_stands_in_alone
    assert_equal '["no guest thread is free", :went_on]', run_suspended_runs_child(NESTED_IN_A_FINALIZER),
                 "as the process exits, a Sandbox#eval a finalizer makes must answer though a Sandbox#eval its " \
                 "Service makes finds no guest thread free and raises, and the process must exit cleanly"
  end

  RESUMED_BY_A_FINALIZER = <<~RUBY
    suspending.bind("Host::Each", ->(&block) { block.call })
    FIBERS = Array.new(2) { Fiber.new { suspending.eval(ARGV.fetch(0) + "; 1").value } }
    FIBERS.each(&:resume)
    KEPT = Object.new
    ObjectSpace.define_finalizer(KEPT, ->(_id) { $stdout.syswrite(FIBERS.map(&:resume).inspect) })
    in_an_ensure_at_exit { waiting.eval("6 * 7") }
  RUBY

  # @behavior S-336
  def test_a_run_raises_behind_fibers_the_main_thread_may_still_resume
    ["Host::Suspend.call", "Host::Each.call { Host::Suspend.call }"].each do |script|
      assert_equal "no guest thread is free[1, 1]", run_suspended_runs_child(RESUMED_BY_A_FINALIZER, script),
                   "as the process exits, a Sandbox#eval in another Thread's ensure must raise while two Fibers of " \
                   "the main Thread, suspended running #{script.inspect}, keep both guest threads, and both must " \
                   "answer once a finalizer resumes them"
    end
  end

  # The guest thread another Thread's run holds comes free, so the run waits.
  BEHIND_ANOTHER_THREAD = <<~RUBY
    fiber = Fiber.new { suspending.eval("Host::Suspend.call") }
    fiber.resume
    arrived = Queue.new
    waiting.bind("Host::Stand", lambda do
      arrived << 1
      sleep 0.001 until waiting.stat(:waiting_runs) == 1
    end)
    in_an_ensure_at_exit { waiting.eval("Host::Stand.call") }
    in_an_ensure_at_exit do
      arrived.pop
      $stdout.syswrite(waiting.eval("6 * 7").value.inspect)
    end
  RUBY

  # @behavior S-338
  def test_a_run_waits_behind_a_run_of_a_thread_that_goes_on
    assert_equal "42", run_suspended_runs_child(BEHIND_ANOTHER_THREAD),
                 "as the process exits, a Sandbox#eval in a Thread's ensure must wait and answer while a suspended " \
                 "Fiber of the main Thread keeps one guest thread and another Thread's run, going on, the other"
  end

  # The Thread that suspended the Fibers ends once the run waits behind them.
  BEHIND_FIBERS_LEFT_MEANWHILE = <<~RUBY
    suspended = Queue.new
    in_an_ensure_at_exit do
      $fibers = Array.new(2) { Fiber.new { suspending.eval("Host::Suspend.call") }.tap(&:resume) }
      suspended << 1
      sleep 0.001 until waiting.stat(:waiting_runs) == 1
    end
    in_an_ensure_at_exit do
      suspended.pop
      $stdout.syswrite(waiting.eval("6 * 7").value.inspect)
    end
  RUBY

  # @behavior S-338
  def test_a_run_answers_after_the_thread_it_waited_behind_ended_and_left_its_fibers
    assert_equal "42", run_suspended_runs_child(BEHIND_FIBERS_LEFT_MEANWHILE),
                 "as the process exits, a Sandbox#eval in a Thread's ensure must answer once another Thread ends " \
                 "whose two suspended Fibers kept both guest threads, as no later run or collection ends theirs"
  end

  # The hook suspends the Fiber that forks, so no child ever starts.
  SUSPENDING_HOOK = "Process.singleton_class.prepend(Module.new { def _fork = Fiber.yield })\n"

  BEHIND_A_FORK = <<~RUBY
    in_an_ensure_at_exit { waiting.eval("6 * 7") }
    KEPT = Fiber.new { fork { exit!(0) } }
    KEPT.resume
  RUBY

  # @behavior S-337
  def test_a_run_raises_behind_a_fork_the_main_thread_left_under_way
    require_fork

    assert_equal "cannot wait for a fork", run_suspended_runs_child(BEHIND_A_FORK, before: SUSPENDING_HOOK),
                 "as the process exits, a Sandbox#eval in another Thread's ensure must raise while a _fork hook " \
                 "keeps a Kernel#fork of the main Thread under way, and the process must exit"
  end

  # Ruby frees the Fiber's run as its last step, so the guest's thread ends
  # the run beside it. How the two fall together differs by process, so the
  # test starts several.
  LEFT_IN_A_SERVICE = <<~RUBY
    KEPT = Fiber.new { suspending.eval("Host::Suspend.call") }
    KEPT.resume
    $stdout.syswrite("exits")
  RUBY

  # @behavior S-351
  def test_a_process_exits_cleanly_past_a_run_its_fiber_never_came_back_to
    4.times do
      assert_equal "exits", run_suspended_runs_child(LEFT_IN_A_SERVICE),
                   "a process must exit cleanly while a Fiber of its main Thread stays suspended in a Service " \
                   "a Sandbox#eval called"
    end
  end
end
