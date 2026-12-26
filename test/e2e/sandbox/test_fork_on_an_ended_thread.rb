# frozen_string_literal: true

require "test_helper"

# E2E — a fork, or runs waiting for one, on Fibers whose Threads ended, through
# the real guest binary. Ruby's own collections are disabled in the child, so
# none gives back what they hold.
class TestE2EForkOnAnEndedThread < Minitest::Test
  include ForkingChild

  ANSWER = <<~RUBY
    run = Thread.new { sandbox.eval("6 * 7").value }
    answer = run.join(20) ? run.value : :unanswered
  RUBY

  RUNS_LEFT_WAITING = (PAUSING_HOOK + GuestThreadsChild::NEVER_RESUMES + <<~RUBY).freeze
    Kobako.max_guest_threads = 2
    GC.disable
    left = Kobako::Sandbox.new(wasm_path: WASM, gvl: :release)
    forking = pause_a_fork
    2.times { leave_waiting(left) }
    waited = left.stat(:waiting_runs)
    $resume << 1
    forked = forking.value
    #{ANSWER}
    print [waited, forked, answer].inspect
  RUBY

  # @behavior S-333
  def test_a_run_answers_after_runs_waiting_for_a_fork_on_ended_threads_kept_every_guest_thread
    assert_equal "[2, :forked, 42]", run_forking_child(RUNS_LEFT_WAITING),
                 "Sandbox#eval must answer after two runs that waited for a Kernel#fork, on Fibers whose Threads " \
                 "ended, kept both guest threads, before Ruby collects those Fibers"
  end

  # The hook suspends the Fiber that forks, so no child ever starts.
  FORK_LEFT_UNDER_WAY = <<~RUBY.freeze
    $suspends = true
    Process.singleton_class.prepend(Module.new do
      def _fork
        Fiber.yield if $suspends
        super
      end
    end)
    GC.disable
    sandbox
    Thread.new { Fiber.new { fork { exit!(0) } }.resume }.join
    $suspends = false
    #{ANSWER}
    print [answer, fork_outcome].inspect
  RUBY

  # @behavior S-334
  def test_a_run_answers_after_a_fork_was_left_under_way_on_an_ended_thread
    assert_equal "[42, :forked]", run_forking_child(FORK_LEFT_UNDER_WAY),
                 "Sandbox#eval must answer after a _fork hook suspended the Fiber of a Kernel#fork whose Thread " \
                 "then ended, and a later Kernel#fork must go on"
  end
end
