# frozen_string_literal: true

require "test_helper"

# E2E — a run releasing the GVL waiting on its guest under a Fiber scheduler,
# Async's. The run waits as a Thread waits on a descriptor, which Ruby hands
# to any scheduler. A scheduler belongs to the Thread that set it, so each
# case runs in a child.
class TestE2EFiberSchedulerWait < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  PRELUDE = <<~RUBY
    require "kobako"
    require "async"
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: :release, timeout: 30)
  RUBY

  # Ends a child whose Async has no worker pool before it runs anything.
  WORKER_POOL = <<~RUBY
    require "async"
    abort "no-worker-pool" unless defined?(IO::Event::WorkerPool)
  RUBY

  # Each guest marks its file on a shared +Tmpfs+, then computes until the
  # other's is there, so both finish only if the scheduler runs the other
  # run's fiber while the first waits on its guest; run one after the other,
  # they would reach their deadline instead. A guest spinning on a check
  # allocates as fast as it asks, so its memory is not capped.
  OVERLAP_CHILD = PRELUDE + <<~RUBY
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: :release, timeout: 30, memory_limit: nil)
                             .mount("/t", Kobako::Filesystem::Tmpfs.new, access: :read_write)
    meet = ->(me, other) { %(File.write("/t/\#{me}", "1"); nil until File.exist?("/t/\#{other}"); :met) }
    met = Sync do |task|
      [%w[a b], %w[b a]].map { |me, other| task.async { sandbox.eval(meet.(me, other)).value } }.map(&:wait)
    end
    print met.inspect
  RUBY

  # The guest says it started, then computes without end, so only the stop
  # ends the run before its deadline.
  STOP_CHILD = PRELUDE + <<~RUBY
    started = Thread::Queue.new
    sandbox.bind("Started", -> { started << true })
    ended = Sync do |task|
      run = task.async do
        sandbox.eval("Started.call; loop { }")
      rescue Kobako::TimeoutError
        :deadline
      end
      started.pop
      run.stop
      run.wait
    end
    print [ended == :deadline, sandbox.eval("1 + 1").value].inspect
  RUBY

  # A mount's block runs another Sandbox on the same Tmpfs as its run writes:
  # once on a task it schedules and leaves, which waits until the block's run
  # lets go, and once on an Enumerator it resumes, which waits on the block's
  # run while that run waits on it, until the inner run's timeout. Each case
  # has a scheduler of its own.
  OWN_LOCKS_CHILD = PRELUDE + <<~RUBY
    write_beside = lambda do |on_fiber|
      tmpfs = Kobako::Filesystem::Tmpfs.new
      inner = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: :release, timeout: 1)
                             .mount("/data", tmpfs, access: :read_write)
      write = lambda do
        inner.eval('File.write("/data/b", "2"); :wrote').value
      rescue Kobako::SandboxError, Kobako::TimeoutError => e
        e.class
      end
      Sync do |task|
        seen = nil
        Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: :release)
                       .mount("/data", tmpfs, access: :read_write) { seen ||= on_fiber.call(task, write) }
                       .eval('File.write("/data/a", "1")')
        seen.respond_to?(:wait) ? seen.wait : seen
      end
    end
    scheduled = write_beside.call(->(task, write) { task.async { write.call } })
    resumed = write_beside.call(->(_task, write) { Enumerator.new { |y| y << write.call }.next })
    print [scheduled, resumed].inspect
  RUBY

  # @behavior S-266
  def test_a_run_on_a_fiber_a_fiber_scheduler_takes_the_wait_of_holds_locks_as_its_own_run
    assert_equal "[:wrote, Kobako::TimeoutError]", run_under_a_scheduler(OWN_LOCKS_CHILD),
                 "a Sandbox#eval with gvl: :release on an Async task a mount's block schedules and leaves must " \
                 "write once the block's run lets go of the Tmpfs, and one on an Enumerator the block resumes " \
                 "must fail only at its timeout"
  end

  # @behavior S-234
  def test_a_run_waiting_on_its_guest_lets_a_fiber_scheduler_run_other_fibers
    assert_equal "[:met, :met]", run_under_a_scheduler(OVERLAP_CHILD),
                 "two Sandbox#eval runs with gvl: :release on Fibers of one Thread under Async, each guest " \
                 "only computing until the other's began, must both finish"
  end

  # @behavior S-235
  def test_a_fiber_scheduler_stopping_a_fiber_whose_run_waits_ends_that_run
    assert_equal "[false, 2]", run_under_a_scheduler(STOP_CHILD),
                 "an Async task stopped while its Sandbox#eval with gvl: :release waits on a guest computing " \
                 "without end must end before the run's deadline, and the next run must answer"
  end

  private

  # On Windows a run's wait reaches a scheduler only through
  # +blocking_operation_wait+, which Async offers with its worker pool, and
  # io-event builds that only where Ruby offers the hook's operations.
  def run_under_a_scheduler(script)
    return run_ruby(script) unless Gem.win_platform?

    run_ruby(WORKER_POOL + script, env: { "ASYNC_SCHEDULER_WORKER_POOL" => "true" })
  rescue Minitest::Assertion => e
    raise unless e.message.include?("no-worker-pool")

    flunk "Async's worker pool is not built under CI, so no test here witnesses Windows" if ENV["CI"]
    skip "Async's worker pool needs a Ruby whose scheduler hook it can build on"
  end
end
