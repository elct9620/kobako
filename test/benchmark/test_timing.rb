# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/timing"

# A sample runs a step at least its row's iterations and for at least the
# run duration, and keeps each call's time so its percentiles can be read.
class KobakoBenchTimingTest < Minitest::Test
  TIMING = Kobako::Bench::Timing

  def test_a_sample_runs_its_iterations_and_then_until_the_run_duration_passes
    assert_equal 3, TIMING.sample(3, 0) { nil }.size, "a sample must run no fewer calls than its iterations"

    start = TIMING.now
    TIMING.sample(1, 0.05) { nil }

    assert_operator TIMING.now - start, :>=, 0.05, "a sample must run for at least its run duration"
  end

  def test_percentiles_are_read_only_from_enough_calls
    many = TIMING.latency(Array.new(99) { 0.001 } + [0.1])
    few = TIMING.latency([0.001, 0.1])

    assert_in_delta 0.001, many["p50"], 1e-9, "the median must be the middle call's time"
    assert_operator many["p99"], :>, 0.001, "the 99th percentile must reach toward the slowest calls"
    assert_nil few["p99"], "too few calls must give no 99th percentile, which would be the largest time"
    assert_in_delta 0.0505, few["time"], 1e-9, "the time must be the mean of every call"
  end
end
