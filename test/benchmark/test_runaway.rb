# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/v2/runaway"

# A runaway row reads how soon kobako stopped a script, so a script it
# never stopped must fail the row rather than read as fast.
class KobakoBenchV2RunawayTest < Minitest::Test
  include GuestGuard

  RUNAWAY = Kobako::Bench::V2::Runaway

  def setup
    require_guest_binary(File.expand_path("../../data/kobako.wasm", __dir__), build: "rake wasm:build")
  end

  def test_a_script_that_was_never_stopped_fails_the_row
    error = assert_raises(RuntimeError) { RUNAWAY.stopped(Kobako::TimeoutError) { Kobako::Sandbox.new.eval("nil") } }

    assert_match(/never stopped/, error.message, "a runaway script that ended without being stopped must fail its row")
  end

  def test_a_loop_runs_past_its_timeout_by_no_more_than_the_ticks_allow
    sandbox = Kobako::Sandbox.new(sample_rate: 0, timeout: RUNAWAY::TIMEOUT)

    assert_operator RUNAWAY.overshoot(sandbox)["overshoot"], :<, RUNAWAY::TIMEOUT,
                    "a runaway loop must stop within a fraction of its timeout, not run on"
  end
end
