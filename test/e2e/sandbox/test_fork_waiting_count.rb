# frozen_string_literal: true

require "test_helper"

# E2E — a run held back by a fork under way, as a Sandbox counts its runs
# waiting, through the real guest binary.
class TestE2EForkWaitingCount < Minitest::Test
  include ForkingChild

  COUNT_DURING_A_WAIT = <<~RUBY
    queue = Queue.new
    blocker = BlocksUntilFilled.new(queue)
    blocked = sandbox.bind("Blocker", blocker)
    forking = pause_a_fork
    run = Thread.new { blocked.eval("Blocker.wait; :ended").value }
    ChildHandshake.wait_until("the run never waited on the fork") { blocked.stat(:waiting_runs) == 1 }
    $resume << 1
    forking.value
    blocker.await_arrival
    entered = blocked.stat(:waiting_runs)
    queue << 1
    print [entered, run.value].inspect
  RUBY

  # @behavior S-265
  def test_a_run_waiting_on_a_fork_counts_among_the_waiting_runs
    assert_equal "[0, :ended]", run_forking_child(PAUSING_HOOK + COUNT_DURING_A_WAIT),
                 "Sandbox#stat(:waiting_runs) must count a Sandbox#eval waiting while Kernel#fork stops in a " \
                 "_fork hook, and count no run once the fork returned and the run went on into a Service"
  end

  STOPPED_DURING_A_WAIT = <<~RUBY
    require "async"
    waiting = sandbox
    forking = pause_a_fork
    counts = Sync do |task|
      run = task.async { waiting.eval("1").value }
      before = waiting.stat(:waiting_runs)
      run.stop
      run.wait
      [before, waiting.stat(:waiting_runs)]
    end
    $resume << 1
    print [counts, forking.value, waiting.eval("2").value, fork_outcome].inspect
  RUBY

  # @behavior S-249
  def test_a_fiber_scheduler_stopping_a_fiber_ends_its_wait_for_a_fork
    assert_equal "[[1, 0], :forked, 2, :forked]", run_forking_child(PAUSING_HOOK + STOPPED_DURING_A_WAIT),
                 "an Async task stopped while its Sandbox#eval waits for another Thread's Kernel#fork must wait " \
                 "no more, and that fork, a run, and a fork after it must each go on"
  end

  # Two runs waiting on the fork take both guest threads, so the third waits
  # for one behind them.
  COUNT_IN_A_CHILD = <<~RUBY
    Kobako.max_guest_threads = 2
    waiting = sandbox
    forking = pause_a_fork
    runs = Array.new(3) { |at| Thread.new { waiting.eval(at.to_s).value } }
    ChildHandshake.wait_until("the runs never all waited") { waiting.stat(:waiting_runs) == 3 }
    reader, writer = IO.pipe
    pid = fork do
      inherited = waiting.stat(:waiting_runs)
      GC.start(full_mark: true, immediate_sweep: true)
      writer.write([inherited, waiting.stat(:waiting_runs)].inspect)
      writer.close
      exit!(0)
    end
    writer.close
    Process.wait(pid)
    parent = waiting.stat(:waiting_runs)
    $resume << 1
    forking.value
    print [reader.read, parent, runs.map(&:value), waiting.stat(:waiting_runs)].inspect
  RUBY

  # @behavior S-320
  def test_a_forked_child_counts_none_of_its_parents_runs_waiting
    assert_equal '["[0, 0]", 3, [0, 1, 2], 0]', run_forking_child(PAUSING_HOOK + COUNT_IN_A_CHILD),
                 "Sandbox#stat(:waiting_runs) must answer 0 in a child forked beside three Sandbox#eval that wait, " \
                 "before and after it collects garbage, and in the parent 3 until they go on and 0 once they answered"
  end
end
