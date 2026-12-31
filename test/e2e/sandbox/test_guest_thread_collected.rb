# frozen_string_literal: true

require "test_helper"

# E2E — a Fiber left suspended as its run waits for a guest thread, or stands
# on one, and then collected. Its run never returns to give up what it holds,
# so the collector's freeing it does.
class TestE2EGuestThreadCollected < Minitest::Test
  include E2eGuestHelper
  include GuestThreadsChild

  # The Fiber waits behind a Thread's run, on a Thread that then ends, and is
  # collected. The count of runs each fill stands shows whether a thread was
  # lost to it.
  COLLECTED_CHILD = (NEVER_RESUMES + <<~RUBY).freeze
    sandbox = Kobako::Sandbox.new(wasm_path: WASM, gvl: :release)
    standing = HoldsRuns.new(sandbox)
    waiter = standing.fill
    leave_waiting(sandbox)
    behind = sandbox.stat(:waiting_runs)
    20.times do
      break if sandbox.stat(:waiting_runs) == 1

      GC.start(full_mark: true, immediate_sweep: true)
    end
    collected = sandbox.stat(:waiting_runs)
    thread_count = standing.threads.size
    standing.release_all(more: 1)
    (standing.threads + [waiter]).each(&:join)
    again = HoldsRuns.new(Kobako::Sandbox.new(wasm_path: WASM, gvl: :release))
    last = again.fill
    again.release_all(more: 1)
    (again.threads + [last]).each(&:join)
    print [behind, collected, again.threads.size == thread_count].inspect
  RUBY

  # @behavior S-293
  def test_a_fiber_collected_as_it_waits_for_a_guest_thread_gives_its_place_up
    assert_equal "[2, 1, true]", run_guest_threads_child(COLLECTED_CHILD),
                 "a Fiber suspended as its Sandbox#eval waits for a guest thread, on a Thread that ended, must " \
                 "leave Sandbox#stat(:waiting_runs) at the one run still waiting once collected, and later runs " \
                 "must stand on as many guest threads as before"
  end

  # Two runs hold both guest threads, each suspended in a Service as many
  # guest blocks deep as the argument says, each block called by a Service.
  IN_GUEST_BLOCKS = <<~RUBY
    Kobako.max_guest_threads = 2
    suspending = Kobako::Sandbox.new(wasm_path: WASM)
    suspending.bind("Host::Suspend", -> { Fiber.yield })
    suspending.bind("Host::Each", ->(&block) { block.call })
    depth = Integer(ARGV.fetch(0))
    script = ("Host::Each.call { " * depth) + "Host::Suspend.call" + (" }" * depth)
    Thread.new { 2.times { Fiber.new { suspending.eval(script) }.resume } }.join
    20.times { GC.start(full_mark: true, immediate_sweep: true) }
    run = Thread.new { Kobako::Sandbox.new(wasm_path: WASM).eval("6 * 7").value }
    print(run.join(20) ? run.value : :unanswered)
  RUBY

  # @behavior S-332
  def test_a_run_whose_fiber_never_returns_to_a_guest_block_ends
    [1, 3].each do |depth|
      assert_equal "42", run_guest_threads_child(IN_GUEST_BLOCKS, depth.to_s),
                   "Sandbox#eval must answer once Ruby collected two Fibers that kept both guest threads, each " \
                   "suspended in a Service #{depth} guest blocks deep on a Thread that ended"
    end
  end
end
