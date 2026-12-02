# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/runaway"

# A runaway row reads how soon kobako stopped a script, so a script it
# never stopped must fail the row rather than read as fast.
class KobakoBenchRunawayTest < Minitest::Test
  include GuestGuard

  RUNAWAY = Kobako::Bench::Runaway

  def setup
    require_guest_binary(File.expand_path("../../data/kobako.wasm", __dir__), build: "rake wasm:build")
  end

  def test_a_script_that_was_never_stopped_fails_the_row
    error = assert_raises(RuntimeError) { RUNAWAY.stopped(Kobako::TimeoutError) { Kobako::Sandbox.new.eval("nil") } }

    assert_match(/never stopped/, error.message, "a runaway script that ended without being stopped must fail its row")
  end

  # How long the loop ran on is the row's own reading, which a busy host
  # stretches, so only that the row reads one is held here.
  def test_a_loop_stopped_at_its_timeout_reads_how_long_it_ran_on
    sandbox = Kobako::Sandbox.new(sample_rate: 0, timeout: RUNAWAY::TIMEOUT)

    assert_kind_of Float, RUNAWAY.overshoot(sandbox)["overshoot"],
                   "a runaway loop stopped at its timeout must read the time it ran past it"
  end
end
