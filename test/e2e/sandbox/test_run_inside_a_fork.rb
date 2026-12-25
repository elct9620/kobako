# frozen_string_literal: true

require "test_helper"

# E2E — a run that starts on the Thread whose own fork is under way, through
# the real guest binary. The fork goes on only once that run returns, so a run
# that waited for it would never answer.
class TestE2ERunInsideAFork < Minitest::Test
  include ForkingChild

  # A `_fork` hook that starts a run each of the three ways, and what each
  # answered. Sending a signal to the main Thread runs its handler there
  # before `Process.kill` returns.
  RUNS_INSIDE = <<~RUBY
    def run_inside
      $ran.eval("1").value
    rescue Kobako::TrapError => e
      $inside = e.message.include?("fork is under way")
    end
    FINALIZER = ->(_id) { run_inside }
    def leave_garbage = 100.times { ObjectSpace.define_finalizer(Object.new, FINALIZER) }
    WAYS = {
      hook: -> { run_inside },
      handler: -> { Process.kill("USR1", Process.pid) },
      finalizer: -> { leave_garbage; GC.start }
    }.freeze
    Process.singleton_class.prepend(Module.new do
      def _fork
        WAYS[$way]&.call
        super
      end
    end)
    trap("USR1") { run_inside }
    $ran = sandbox
    outcomes = WAYS.keys.map do |way|
      $inside = nil
      $way = way
      forked = fork_outcome
      $way = nil
      [way, $inside, forked, $ran.eval("6 * 7").value]
    end
    print outcomes.inspect
  RUBY

  # @behavior S-329
  def test_a_run_on_the_thread_whose_fork_is_under_way_raises
    assert_equal "[[:hook, true, :forked, 42], [:handler, true, :forked, 42], [:finalizer, true, :forked, 42]]",
                 run_forking_child(RUNS_INSIDE),
                 "Sandbox#eval in a _fork hook, a trap handler, or a finalizer, on the Thread whose Kernel#fork " \
                 "is under way, must raise Kobako::TrapError naming the fork, and the fork must go on, as must a " \
                 "Sandbox#eval after it"
  end

  # The hook sleeps through the scheduler, which runs the other Fiber
  # meanwhile.
  RUN_ON_ANOTHER_FIBER = <<~RUBY
    require "async"
    Process.singleton_class.prepend(Module.new do
      def _fork
        ChildHandshake.wait_until("the run never waited on the fork") { $waiting.stat(:waiting_runs) == 1 }
        super
      end
    end)
    $waiting = sandbox
    answers = Sync do |task|
      forking = task.async { Process.wait(fork { exit!(0) }); $?.success? }
      run = task.async { $waiting.eval("6 * 7").value }
      [forking.wait, run.wait]
    end
    print answers.inspect
  RUBY

  # @behavior S-329
  def test_a_run_on_another_fiber_a_scheduler_runs_waits_for_the_fork
    assert_equal "[true, 42]", run_forking_child(RUN_ON_ANOTHER_FIBER),
                 "under Async, a Sandbox#eval on one Fiber while another Fiber's Kernel#fork stands in a _fork hook " \
                 "must wait for that fork and then answer"
  end
end
