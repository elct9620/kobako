# frozen_string_literal: true

require "test_helper"

# E2E — a Fiber left suspended as its run waits for a fork, and then
# collected, through the real guest binary. Its run never returns to give back
# what it holds, so the collector's freeing it does.
class TestE2EForkWaitCollected < Minitest::Test
  include ForkingChild

  # The handler switches away from the Fiber whose run waits, which nothing
  # reaches afterwards. The runs after it stand on every guest thread there
  # is.
  COLLECTED_AS_IT_WAITS = <<~RUBY
    require "weakref"
    Kobako.max_guest_threads = 2
    waiting = sandbox
    trap("USR1") { Fiber.yield(:suspended) }
    forking = pause_a_fork
    suspended = false
    signal_as_it_waits(waiting) { suspended }
    abandon = lambda do
      fiber = Fiber.new { waiting.eval("1") }
      suspended = fiber.resume
      WeakRef.new(fiber)
    end
    ref = Fiber.new { abandon.call }.resume
    forked = forking.value
    deep = ->(n) { n.zero? ? 0 : deep.call(n - 1) }
    100.times do
      break unless ref.weakref_alive?

      deep.call(200)
      GC.start(full_mark: true, immediate_sweep: true)
    end
    abort "100 collections kept the suspended Fiber; something else reaches it" if ref.weakref_alive?
    release = Queue.new
    arrived = Queue.new
    runs = Array.new(2) do
      calling = sandbox.bind("Host::Meet", -> { arrived << 1; release.pop })
      Thread.new { calling.eval("Host::Meet.call").value }
    end
    met = Array.new(2) { arrived.pop(timeout: 20) }
    2.times { release << 1 }
    print [forked, waiting.stat(:waiting_runs), met, runs.map(&:value), fork_outcome].inspect
  RUBY

  # @behavior S-324
  def test_a_fiber_collected_as_its_run_waits_for_a_fork_gives_back_what_it_holds
    assert_equal "[:forked, 0, [1, 1], [1, 1], :forked]",
                 run_forking_child(PAUSING_HOOK + SIGNAL_THE_WAITING_THREAD + COLLECTED_AS_IT_WAITS),
                 "a Fiber left suspended as its Sandbox#eval waits for a fork must, once collected, leave " \
                 "Sandbox#stat(:waiting_runs) at 0, two later runs at once with Kobako.max_guest_threads at 2, and " \
                 "a later fork going on"
  end
end
