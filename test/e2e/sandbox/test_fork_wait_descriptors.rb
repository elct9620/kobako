# frozen_string_literal: true

require "test_helper"

# E2E — the descriptors a run's caller waits on, through the real guest
# binary, once its Fiber is left suspended in the wait and collected. Ruby
# frees that Fiber's stack without unwinding it, so what the wait held there
# would never close.
class TestE2EForkWaitDescriptors < Minitest::Test
  include ForkingChild

  # Each round's trap handler switches away from a Fiber whose run waits, for a
  # paused fork or for its guest. Ruby scans the stack conservatively and may
  # keep the last round's Fiber, which holds one pipe's two ends, so the
  # child prints whether more than that stayed open.
  LEFT_WAITING = <<~RUBY
    ROUNDS = 8
    def descriptors = Dir.children("/dev/fd").size

    def collect
      deep = ->(n) { n.zero? ? 0 : deep.call(n - 1) }
      deep.call(200)
      2.times { GC.start(full_mark: true, immediate_sweep: true) }
    end

    def leave(sandbox, script)
      Fiber.new { Fiber.new { sandbox.eval(script) }.resume }.resume
    end

    def kept_open_after_each
      collect
      before = descriptors
      ROUNDS.times { yield; collect }
      descriptors - before > 2
    end

    waiting = Kobako::Sandbox.new(wasm_path: WASM, gvl: :release)
    computes = Queue.new
    waiting.bind("Host::Computes", -> { computes << 1 })
    waiting.eval("1")
    left = false
    trap("USR1") { left = true; Fiber.yield }
    for_a_fork = kept_open_after_each do
      left = false
      forking = pause_a_fork
      signal_as_it_waits(waiting) { left }
      leave(waiting, "1")
      forking.join
    end
    for_its_guest = kept_open_after_each do
      # The Service answers without a stop, so the caller stops only as it
      # waits for its guest again.
      Thread.new do
        computes.pop
        ChildHandshake.wait_until("the run never waited for its guest") { Thread.main.stop? }
        Process.kill("USR1", Process.pid)
      end
      leave(waiting, "Host::Computes.call; loop {}")
    end
    print [for_a_fork, for_its_guest].inspect
  RUBY

  # @behavior S-327
  def test_a_fiber_collected_as_its_run_waits_leaves_no_descriptor_open
    assert_equal "[false, false]",
                 run_forking_child(PAUSING_HOOK + SIGNAL_THE_WAITING_THREAD + LEFT_WAITING),
                 "Fibers left suspended as their Sandbox#eval waits for another Thread's fork, or for its own " \
                 "script to end, and then collected, must leave the process no descriptor more than before"
  end
end
