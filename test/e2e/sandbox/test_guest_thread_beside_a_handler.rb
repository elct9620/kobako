# frozen_string_literal: true

require "test_helper"

# E2E — a run a trap handler starts on the Thread whose own run waits for a
# guest thread, through the real guest binary. The waiting run is handed the
# next thread first and goes on only once the handler returns, so the handler's
# run is refused rather than left behind it.
class TestE2EGuestThreadBesideAHandler < Minitest::Test
  include E2eGuestHelper
  include GuestThreadsChild

  # A handler's run that waits too never answers, so the script ends there with
  # what never happened.
  HANDLER_CHILD = <<~RUBY
    gvl = ARGV.fetch(0).to_sym
    standing = HoldsRuns.new(Kobako::Sandbox.new(wasm_path: WASM, gvl:))
    waiter = standing.fill
    waiting, handling = Array.new(2) { Kobako::Sandbox.new(wasm_path: WASM, gvl:) }
    refused = nil
    trap("USR1") do
      handling.eval("1")
      refused = false
    rescue Kobako::TrapError => e
      refused = e.message.include?("no guest thread is free")
    end
    Thread.new do
      ChildHandshake.wait_until("the run never waited for a thread") { waiting.stat(:waiting_runs) == 1 }
      Process.kill("USR1", Process.pid)
      ChildHandshake.wait_until("the handler's run was neither refused nor answered") { !refused.nil? }
      standing.release_all(more: 1)
    end
    answer = waiting.eval("6 * 7").value
    print [refused, answer, (standing.threads + [waiter]).map(&:value).uniq].inspect
  RUBY

  # @behavior S-326
  def test_a_trap_handlers_run_raises_while_the_run_it_interrupts_waits_for_a_guest_thread
    skip "Windows has no SIGUSR1" if Gem.win_platform?

    %w[hold release].each do |gvl|
      assert_equal "[true, 42, [1]]", run_guest_threads_child(HANDLER_CHILD, gvl),
                   "a Sandbox#eval (gvl: #{gvl}) in a trap handler of the Thread whose own Sandbox#eval waits " \
                   "for a guest thread must raise Kobako::TrapError saying no guest thread is free, and the " \
                   "waiting one must answer once another run ends"
    end
  end
end
