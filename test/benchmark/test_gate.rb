# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/gate"

# The gate judges a row by the counts the current version shares with the
# previous one from the same session.
class KobakoBenchGateTest < Minitest::Test
  GATE = Kobako::Bench::Gate

  def side(instructions: 1000.0, allocations: 100.0, time: 1.0, spread: 0.01)
    { "instructions" => instructions, "allocations" => allocations, "time" => time, "spread" => spread }
  end

  def test_counts_within_the_threshold_pass
    assert_equal "pass", GATE.verdict(side, side(instructions: 1090.0, allocations: 109.0), gated: true),
                 "counts rising less than 10% must pass the gate"
  end

  def test_instructions_past_the_threshold_are_a_regression
    assert_equal "regression", GATE.verdict(side, side(instructions: 1110.0), gated: true),
                 "instructions rising past 10% must be reported as a regression"
  end

  def test_allocations_past_the_threshold_are_a_regression
    assert_equal "regression", GATE.verdict(side, side(allocations: 111.0), gated: true),
                 "allocations rising past 10% must be reported as a regression"
  end

  def test_allocations_rising_from_none_are_a_regression
    assert_equal "regression", GATE.verdict(side(allocations: 0.0), side(allocations: 1.0), gated: true),
                 "a row allocating where the previous version allocated nothing must be a regression"
  end

  def test_a_spread_past_half_the_threshold_is_unstable
    assert_equal "unstable", GATE.verdict(side(spread: 0.06), side(instructions: 2000.0), gated: true),
                 "a row whose spread passes 5% must be reported unstable rather than judged"
  end

  def test_a_row_without_a_previous_version_is_new
    assert_equal "new", GATE.verdict(nil, side, gated: true), "a row the previous version lacks must be new"
  end

  def test_a_session_that_does_not_gate_judges_no_row
    assert_equal "ungated", GATE.verdict(side, side(instructions: 2000.0), gated: false),
                 "a session on a platform without counts must gate no row"
  end

  def test_a_row_measured_loaded_on_either_side_is_ungated
    loaded_side = side(instructions: 2000.0).merge("loaded" => true)

    assert_equal "ungated", GATE.verdict(side, loaded_side, gated: true),
                 "a current side measured on a busy machine must not be judged"
    assert_equal "ungated", GATE.verdict(side.merge("loaded" => true), side, gated: true),
                 "a previous side measured on a busy machine must not be judged"
  end

  def test_a_row_without_counts_is_ungated
    assert_equal "ungated", GATE.verdict(side(instructions: nil), side(instructions: nil), gated: true),
                 "a row timed without counts must not be gated"
  end

  def test_a_time_moving_past_the_threshold_is_noted
    assert_equal "time moved 1.50x", GATE.note(side, side(time: 1.5)),
                 "a time moving past 10% must be noted beside the verdict"
    assert_nil GATE.note(side, side(time: 1.05)), "a time within 10% must carry no note"
  end
end
