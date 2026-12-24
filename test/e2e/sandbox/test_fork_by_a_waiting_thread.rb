# frozen_string_literal: true

require "test_helper"

# E2E — a fork by the Thread whose own run waits on another Thread's fork,
# through the real guest binary. The run would go on in the child, where no
# fork is under way to end its wait.
class TestE2EForkByAWaitingThread < Minitest::Test
  include ForkingChild

  # The handler forks on the main Thread, whose own run waits on the fork.
  FORK_FROM_THE_WAITING_THREAD = <<~RUBY
    waiting = sandbox
    beside = nil
    trap("USR1") { beside = Array(fork_outcome).first }
    forking = pause_a_fork
    Thread.new do
      ChildHandshake.wait_until("the run never waited on the fork") { waiting.stat(:waiting_runs) == 1 }
      Process.kill("USR1", Process.pid)
      ChildHandshake.wait_until("the handler never forked") { beside }
      $resume << 1
    end
    answer = waiting.eval("6 * 7").value
    print [beside, answer, forking.value, fork_outcome].inspect
  RUBY

  # @behavior S-321
  def test_a_fork_by_the_thread_whose_run_waits_on_a_fork_raises
    assert_equal "[:raised, 42, :forked, :forked]",
                 run_forking_child(PAUSING_HOOK + FORK_FROM_THE_WAITING_THREAD),
                 "Kernel#fork in a trap handler of the Thread whose Sandbox#eval waits for another Thread's fork " \
                 "must raise RuntimeError, the run must then answer, and a fork after it must go on"
  end
end
