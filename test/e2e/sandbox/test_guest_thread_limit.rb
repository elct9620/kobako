# frozen_string_literal: true

require "test_helper"

# E2E — the limit a Host App sets on the guest threads that carry a run at
# once. The limit is the process's, so each case sets it in a child.
class TestE2EGuestThreadLimit < Minitest::Test
  include E2eGuestHelper
  include GuestThreadsChild

  SET_CHILD = <<~RUBY
    Kobako.guest_thread_limit = 3
    standing = Standing.new(Kobako::Sandbox.new(wasm_path: WASM, gvl: ARGV.fetch(0).to_sym))
    waiter = standing.fill
    stood = standing.threads.size
    standing.release_all(more: 1)
    (standing.threads + [waiter]).each(&:join)
    print [stood, Kobako.guest_thread_limit].inspect
  RUBY

  # Two runs wait behind two standing; no run is let go before the limit
  # rises, so only the limit can start them.
  RAISED_CHILD = <<~RUBY
    Kobako.guest_thread_limit = 2
    sandbox = Kobako::Sandbox.new(wasm_path: WASM, gvl: ARGV.fetch(0).to_sym)
    standing = Standing.new(sandbox)
    waiters = [standing.fill, standing.start_waiting(2)]
    Kobako.guest_thread_limit = 4
    arrived = [standing.await_arrival, standing.await_arrival]
    standing.release_all(more: 2)
    (standing.threads + waiters).each(&:join)
    print [standing.threads.size, arrived].inspect
  RUBY

  # Four runs stand as the limit falls to two. The run waiting may start only
  # once one stands, so it is still waiting after two of the four ended.
  LOWERED_CHILD = <<~RUBY
    Kobako.guest_thread_limit = 4
    standing = Standing.new(Kobako::Sandbox.new(wasm_path: WASM, gvl: ARGV.fetch(0).to_sym))
    waiter = standing.fill
    Kobako.guest_thread_limit = 2
    waited = Array.new(2) do |at|
      standing.release
      standing.threads[at].join
      standing.await_arrival(1)
    end
    standing.release
    arrived = standing.await_arrival
    standing.release_all
    (standing.threads + [waiter]).each(&:join)
    print [standing.threads.size, waited, arrived].inspect
  RUBY

  REFUSED_CHILD = <<~RUBY
    Kobako.guest_thread_limit = 4
    refused = [1, nil].map do |limit|
      Kobako.guest_thread_limit = limit
    rescue ArgumentError, TypeError => e
      e.class
    end
    print [refused, Kobako.guest_thread_limit].inspect
  RUBY

  # @behavior S-294
  def test_a_host_app_sets_how_many_guest_threads_carry_a_run_at_once
    %w[hold release].each do |gvl|
      assert_equal "[3, 3]", run_guest_threads_child(SET_CHILD, gvl),
                   "with Kobako.guest_thread_limit = 3, three Sandbox#eval runs (gvl: #{gvl}) must stand in a " \
                   "Service at once, the fourth waiting, and Kobako.guest_thread_limit must answer 3"
    end
  end

  # @behavior S-295
  def test_a_higher_guest_thread_limit_starts_the_runs_waiting_at_once
    %w[hold release].each do |gvl|
      assert_equal "[2, [true, true]]", run_guest_threads_child(RAISED_CHILD, gvl),
                   "raising Kobako.guest_thread_limit from 2 to 4 while two Sandbox#eval runs (gvl: #{gvl}) " \
                   "wait behind two standing in a Service must start both, with no run let go"
    end
  end

  # @behavior S-296
  def test_a_lower_guest_thread_limit_ends_no_run
    %w[hold release].each do |gvl|
      assert_equal "[4, [nil, nil], true]", run_guest_threads_child(LOWERED_CHILD, gvl),
                   "lowering Kobako.guest_thread_limit from 4 to 2 while four Sandbox#eval runs (gvl: #{gvl}) " \
                   "stand in a Service must leave them standing, and start the run waiting only once three ended"
    end
  end

  # @behavior S-297
  def test_a_guest_thread_limit_below_two_is_refused
    assert_equal "[[ArgumentError, TypeError], 4]", run_guest_threads_child(REFUSED_CHILD),
                 "Kobako.guest_thread_limit = 1 must raise ArgumentError and = nil TypeError, leaving the limit 4"
  end
end
