# frozen_string_literal: true

require "test_helper"

# E2E — a run on a new Fiber that Ruby made where a collected one stood,
# through the real guest binary. Ruby frees what one collection found a little
# at a time, so the new Fiber may run before the collected one's run is freed.
class TestE2ERunOnAReusedAddress < Minitest::Test
  include ChildProcess

  # Each round leaves Fibers suspended in their runs, collects them, and runs a
  # new Fiber at the address of one, whose Service collects again. The objects
  # beside each Fiber keep its run in memory Ruby frees later. A round whose
  # new Fibers all stand elsewhere shows nothing, so the child prints whether
  # any did not.
  REUSED_ADDRESS = <<~RUBY
    require "kobako"
    Kobako.max_guest_threads = 200
    KEPT = []
    def sandbox(&service) = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM")).bind("Host::Call", service)
    def address(fiber) = fiber.inspect[/0x\\h+/]

    def leave(suspending)
      threads = Array.new(20) do
        Thread.new do
          fiber = Fiber.new do
            KEPT << Array.new(3000) { Object.new }.last
            suspending.eval("Host::Call.call")
          end
          fiber.resume
          address(fiber)
        end
      end
      threads.map(&:value)
    end

    suspending = sandbox { Fiber.yield }
    collecting = sandbox do
      3.times { GC.start; Array.new(2000) { Object.new } }
      7
    end
    answers = Array.new(25) do
      left = Thread.new { leave(suspending) }.value
      GC.start(full_mark: true, immediate_sweep: false)
      standing = []
      reusing = 40_000.times.find do
        standing << Fiber.new { collecting.eval("Host::Call.call").value }
        left.include?(address(standing.last))
      end
      standing.last.resume if reusing
    end.compact
    print [answers.any?, answers.uniq].inspect
  RUBY

  # @behavior S-325
  def test_a_run_on_a_fiber_where_a_collected_one_stood_answers
    assert_equal "[true, [7]]", run_ruby(REUSED_ADDRESS),
                 "Sandbox#eval on a new Fiber at the address of one collected while suspended in its own " \
                 "Sandbox#eval must answer, and a collection its Service asks for must leave the process standing"
  end
end
