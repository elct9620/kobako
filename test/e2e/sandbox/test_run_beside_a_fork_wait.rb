# frozen_string_literal: true

require "test_helper"

# E2E — a run a trap handler starts on the Thread whose own run waits on
# another Thread's fork, through the real guest binary. Both stand on one
# Fiber, so the handler's must not take the waiting one's place.
class TestE2ERunBesideAForkWait < Minitest::Test
  include ForkingChild

  RUN_IN_A_HANDLER = <<~RUBY
    waiting, handling = sandbox, sandbox
    inner = nil
    trap("USR1") { inner = handling.eval("1 + 1").value }
    forking = pause_a_fork
    signal_as_it_waits(waiting) { handling.stat(:waiting_runs) == 1 }
    answer = waiting.eval("6 * 7").value
    print [inner, answer, forking.value, waiting.stat(:waiting_runs), fork_outcome].inspect
  RUBY

  # @behavior S-322
  def test_a_run_a_trap_handler_starts_leaves_the_waiting_run_its_place
    assert_equal "[2, 42, :forked, 0, :forked]",
                 run_forking_child(PAUSING_HOOK + SIGNAL_THE_WAITING_THREAD + RUN_IN_A_HANDLER),
                 "Sandbox#eval in a trap handler of the Thread whose Sandbox#eval waits for another Thread's fork " \
                 "must answer once the fork returns, and so must the waiting one, and a fork after both must go on"
  end

  # The handler's run is stopped as it waits, by what another Thread raises.
  STOPPED_IN_A_HANDLER = <<~RUBY
    waiting, handling = sandbox, sandbox
    inner = nil
    main = Thread.current
    trap("USR1") do
      handling.eval("1 + 1")
    rescue IOError => e
      inner = e.message
    end
    forking = pause_a_fork
    signal_as_it_waits(waiting) do
      if handling.stat(:waiting_runs) == 1 && !$stopped
        $stopped = true
        main.raise(IOError, "stopped")
      end
      inner
    end
    answer = waiting.eval("6 * 7").value
    print [inner, answer, forking.value].inspect
  RUBY

  # @behavior S-322
  def test_a_trap_handlers_run_stopped_as_it_waits_leaves_the_waiting_run_its_place
    assert_equal '["stopped", 42, :forked]',
                 run_forking_child(PAUSING_HOOK + SIGNAL_THE_WAITING_THREAD + STOPPED_IN_A_HANDLER),
                 "a Thread#raise into the Sandbox#eval of a trap handler, on the Thread whose own Sandbox#eval " \
                 "waits for another Thread's fork, must end the handler's alone, and the waiting one must answer"
  end

  # Two runs hold the two guest threads there are, both waiting on the fork.
  NO_THREAD_IN_A_HANDLER = <<~RUBY
    Kobako.max_guest_threads = 2
    waiting, beside, handling = sandbox, sandbox, sandbox
    inner = nil
    trap("USR1") do
      inner = handling.eval("1 + 1").value
    rescue Kobako::TrapError
      inner = :refused
    end
    forking = pause_a_fork
    other = Thread.new { beside.eval("1").value }
    ChildHandshake.wait_until("the other run never waited on the fork") { beside.stat(:waiting_runs) == 1 }
    signal_as_it_waits(waiting) { inner }
    answer = waiting.eval("6 * 7").value
    print [inner, answer, other.value, forking.value].inspect
  RUBY

  # @behavior S-323
  def test_a_trap_handlers_run_with_no_guest_thread_left_raises
    assert_equal "[:refused, 42, 1, :forked]",
                 run_forking_child(PAUSING_HOOK + SIGNAL_THE_WAITING_THREAD + NO_THREAD_IN_A_HANDLER),
                 "Sandbox#eval in a trap handler must raise Kobako::TrapError where the run it interrupts, waiting " \
                 "for a fork, holds the last guest thread, as neither would go on, and every other run must answer"
  end
end
