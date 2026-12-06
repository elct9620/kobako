# frozen_string_literal: true

require "test_helper"

# E2E — a run that starts under another while every guest thread carries a
# run. The run it starts under keeps a thread until this one returns, so it is
# refused at once rather than left waiting for a thread that never comes.
class TestE2EGuestThreadRefusal < Minitest::Test
  include E2eGuestHelper
  include GuestThreadsChild

  REFUSAL = "no guest thread is free"

  # A Service of a standing run runs another Sandbox once every guest thread
  # carries a run.
  NESTED_CHILD = <<~RUBY.freeze
    sandbox = Kobako::Sandbox.new(wasm_path: WASM, gvl: ARGV.fetch(0).to_sym)
    inner = Kobako::Sandbox.new(wasm_path: WASM)
    arrived = Queue.new
    go = Queue.new
    sandbox.bind("Host::Nest", lambda do
      arrived << true
      go.pop
      inner.eval("1").value
    rescue Kobako::TrapError => e
      e.message.include?("#{REFUSAL}")
    end)
    standing = HoldsRuns.new(sandbox)
    outer = Thread.new { sandbox.eval("Host::Nest.call").value }
    arrived.pop
    waiter = standing.fill
    go << true
    refused = outer.value
    standing.release_all(more: 1)
    print [refused, (standing.threads + [waiter]).map(&:value).uniq].inspect
  RUBY

  # A Fiber is left suspended in its run's Service, and its Thread's root
  # Fiber runs a Sandbox once every guest thread carries a run.
  FIBER_CHILD = <<~RUBY.freeze
    sandbox = Kobako::Sandbox.new(wasm_path: WASM, gvl: ARGV.fetch(0).to_sym)
    sandbox.bind("Host::Yield", -> { Fiber.yield; 1 })
    suspended = Queue.new
    go = Queue.new
    standing = HoldsRuns.new(sandbox)
    beside = Thread.new do
      fiber = Fiber.new { sandbox.eval("Host::Yield.call").value }
      fiber.resume
      suspended << true
      go.pop
      refused = begin
        sandbox.eval("1").value
      rescue Kobako::TrapError => e
        e.message.include?("#{REFUSAL}")
      end
      [refused, fiber.resume]
    end
    suspended.pop
    waiter = standing.fill
    go << true
    answered = beside.value
    standing.release_all(more: 1)
    (standing.threads + [waiter]).each(&:join)
    print answered.inspect
  RUBY

  # @behavior S-289
  def test_a_run_nested_in_a_callback_raises_a_trap_while_no_guest_thread_is_free
    %w[hold release].each do |gvl|
      assert_equal "[true, [1]]", run_guest_threads_child(NESTED_CHILD, gvl),
                   "a Sandbox#eval inside a Service of a run (gvl: #{gvl}), started while every guest thread " \
                   "carries a run, must raise Kobako::TrapError saying no guest thread is free, and every run " \
                   "standing beside it must still answer"
    end
  end

  # @behavior S-290
  def test_a_run_on_another_fiber_no_scheduler_waits_for_raises_a_trap_while_no_guest_thread_is_free
    %w[hold release].each do |gvl|
      assert_equal "[true, 1]", run_guest_threads_child(FIBER_CHILD, gvl),
                   "a Sandbox#eval (gvl: #{gvl}) on a Thread whose other Fiber is suspended in its run's " \
                   "Service, started while every guest thread carries a run, must raise Kobako::TrapError " \
                   "saying no guest thread is free, and the suspended run must answer once resumed"
    end
  end

  # @behavior S-290
  def test_a_run_under_a_fiber_scheduler_that_cannot_take_its_wait_raises_a_trap_while_no_guest_thread_is_free
    skip "only Windows has a Fiber scheduler that cannot take a wait for a guest thread" unless Gem.win_platform?

    %w[hold release].each do |gvl|
      assert_equal "[1, 1]", run_guest_threads_child(NAPPING_FIBERS, gvl),
                   "Sandbox#eval runs (gvl: #{gvl}) on Fibers of one Thread under Async with no worker pool, one " \
                   "more than the guest threads and each sleeping in a Service, must refuse the last with " \
                   "Kobako::TrapError saying no guest thread is free, and answer every other"
    end
  end
end
