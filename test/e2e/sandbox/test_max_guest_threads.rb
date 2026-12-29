# frozen_string_literal: true

require "test_helper"

# E2E — the most guest threads a Host App lets carry a run at once. The
# count is the process's, so each case sets it in a child.
class TestE2EMaxGuestThreads < Minitest::Test
  include E2eGuestHelper
  include GuestThreadsChild

  SET_CHILD = <<~RUBY
    Kobako.max_guest_threads = 3
    standing = HoldsRuns.new(Kobako::Sandbox.new(wasm_path: WASM, gvl: ARGV.fetch(0).to_sym))
    waiter = standing.fill
    stood = standing.threads.size
    standing.release_all(more: 1)
    (standing.threads + [waiter]).each(&:join)
    print [stood, Kobako.max_guest_threads].inspect
  RUBY

  # Two runs wait behind two standing; no run is let go before the most
  # rises, so only raising it can start them.
  RAISED_CHILD = <<~RUBY
    Kobako.max_guest_threads = 2
    sandbox = Kobako::Sandbox.new(wasm_path: WASM, gvl: ARGV.fetch(0).to_sym)
    standing = HoldsRuns.new(sandbox)
    waiters = [standing.fill, standing.start_waiting(2)]
    Kobako.max_guest_threads = 4
    arrived = [standing.await_arrival, standing.await_arrival]
    standing.release_all(more: 2)
    (standing.threads + waiters).each(&:join)
    print [standing.threads.size, arrived].inspect
  RUBY

  # Four runs stand as the most falls to two. The run waiting may start only
  # once one stands, so it is still waiting after two of the four ended.
  LOWERED_CHILD = <<~RUBY
    Kobako.max_guest_threads = 4
    standing = HoldsRuns.new(Kobako::Sandbox.new(wasm_path: WASM, gvl: ARGV.fetch(0).to_sym))
    waiter = standing.fill
    Kobako.max_guest_threads = 2
    waited = Array.new(2) do |at|
      standing.release
      standing.threads[at].join
      standing.await_arrival(0.2)
    end
    standing.release
    arrived = standing.await_arrival
    standing.release_all
    (standing.threads + [waiter]).each(&:join)
    print [standing.threads.size, waited, arrived].inspect
  RUBY

  REFUSED_CHILD = <<~RUBY
    Kobako.max_guest_threads = 4
    refused = [1, nil].map do |count|
      Kobako.max_guest_threads = count
    rescue ArgumentError, TypeError => e
      e.class
    end
    print [refused, Kobako.max_guest_threads].inspect
  RUBY

  # @behavior S-294
  def test_a_host_app_sets_how_many_guest_threads_carry_a_run_at_once
    %w[hold release].each do |gvl|
      assert_equal "[3, 3]", run_guest_threads_child(SET_CHILD, gvl),
                   "with Kobako.max_guest_threads = 3, three Sandbox#eval runs (gvl: #{gvl}) must stand in a " \
                   "Service at once, the fourth waiting, and Kobako.max_guest_threads must answer 3"
    end
  end

  # @behavior S-295
  def test_a_higher_max_guest_threads_starts_the_waiting_runs_at_once
    %w[hold release].each do |gvl|
      assert_equal "[2, [true, true]]", run_guest_threads_child(RAISED_CHILD, gvl),
                   "raising Kobako.max_guest_threads from 2 to 4 while two Sandbox#eval runs (gvl: #{gvl}) " \
                   "wait behind two standing in a Service must start both, with no run let go"
    end
  end

  # @behavior S-296
  def test_a_lower_max_guest_threads_ends_no_run
    %w[hold release].each do |gvl|
      assert_equal "[4, [nil, nil], true]", run_guest_threads_child(LOWERED_CHILD, gvl),
                   "lowering Kobako.max_guest_threads from 4 to 2 while four Sandbox#eval runs (gvl: #{gvl}) " \
                   "stand in a Service must leave them standing, and start the run waiting only once three ended"
    end
  end

  # @behavior S-297
  def test_a_max_guest_threads_below_two_is_refused
    assert_equal "[[ArgumentError, TypeError], 4]", run_guest_threads_child(REFUSED_CHILD),
                 "Kobako.max_guest_threads = 1 must raise ArgumentError and = nil TypeError, leaving it at 4"
  end
end
