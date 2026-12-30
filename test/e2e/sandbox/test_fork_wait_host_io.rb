# frozen_string_literal: true

require "test_helper"

# E2E — the Host App's own IO, through the real guest binary, once the Fiber
# of a waiting run is left suspended and collected. Ruby 3.3 and 3.4 list each
# wait of their own on the waiting Fiber's stack and go through that list as
# any IO closes, so a wait still listed there breaks an IO no run knows of:
# the close raises, or never ends.
class TestE2EForkWaitHostIo < Minitest::Test
  include ForkingChild

  # A trap handler switches away from a Fiber whose run waits, which nothing
  # reaches afterwards.
  LEFT_WAITING = <<~RUBY
    ROUNDS = 4

    def collect
      deep = ->(n) { n.zero? ? 0 : deep.call(n - 1) }
      deep.call(200)
      2.times { GC.start(full_mark: true, immediate_sweep: true) }
    end

    def leave(sandbox, script)
      Fiber.new { Fiber.new { sandbox.eval(script) }.resume }.resume
    end

    def close_pipes
      20.times { IO.pipe.each(&:close) }
      :closed
    rescue IOError => e
      e.message
    end

    waiting = Kobako::Sandbox.new(wasm_path: WASM, gvl: :release)
    left = false
    trap("USR1") { left = true; Fiber.yield }
  RUBY

  # Each round collects, as the next fork would wait for the run left there.
  FOR_A_FORK = (PAUSING_HOOK + SIGNAL_THE_WAITING_THREAD + LEFT_WAITING + <<~RUBY).freeze
    ROUNDS.times do
      left = false
      forking = pause_a_fork
      signal_as_it_waits(waiting) { left }
      leave(waiting, "1")
      forking.join
      collect
    end
    print close_pipes
  RUBY

  # The Service answers without a stop, so the caller stops only as it waits
  # for its guest again. Each run left keeps a guest thread until the collector
  # frees it, so the script sets how many there are.
  FOR_ITS_GUEST = (LEFT_WAITING + <<~RUBY).freeze
    Kobako.max_guest_threads = ROUNDS
    computes = Queue.new
    waiting.bind("Host::Computes", -> { computes << 1 })
    ROUNDS.times do
      Thread.new do
        computes.pop
        ChildHandshake.wait_until("the run never waited for its guest") { Thread.main.stop? }
        Process.kill("USR1", Process.pid)
      end
      leave(waiting, "Host::Computes.call; loop {}")
    end
    collect
    print close_pipes
  RUBY

  # @behavior S-352
  def test_a_fiber_collected_as_its_run_waits_for_a_fork_leaves_the_hosts_pipes_closing
    assert_equal "closed", run_forking_child(FOR_A_FORK),
                 "once Fibers left suspended as their Sandbox#eval waits for another Thread's fork are collected, " \
                 "each end of a later IO.pipe must close without an error"
  end

  # @behavior S-352
  def test_a_fiber_collected_as_its_run_waits_for_its_guest_leaves_the_hosts_pipes_closing
    assert_equal "closed", run_forking_child(FOR_ITS_GUEST),
                 "once Fibers left suspended as their Sandbox#eval waits for its own script to end are collected, " \
                 "each end of a later IO.pipe must close without an error"
  end
end
