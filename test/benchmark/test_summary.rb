# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/v2/row"
require_relative "../../benchmark/v2/summary"

# One version's row is summarised across the session's worker starts.
class KobakoBenchV2SummaryTest < Minitest::Test
  SUMMARY = Kobako::Bench::V2::Summary

  def sample(instructions, time: 1.0, segments: nil)
    { "time" => time, "instructions" => instructions, "allocations" => 10.0, "segments" => segments }
  end

  def test_each_quantity_is_the_median_of_the_starts
    summary = SUMMARY.of([sample(100.0, time: 3.0), sample(300.0, time: 1.0), sample(200.0, time: 2.0)])

    assert_equal 200.0, summary["instructions"], "the instructions must be the median across worker starts"
    assert_equal 2.0, summary["time"], "the time must be the median across worker starts"
  end

  def test_the_spread_is_the_interquartile_range_over_the_median_of_the_counts
    summary = SUMMARY.of([100.0, 102.0, 104.0, 106.0, 108.0].map { |count| sample(count, time: 1.0) })

    assert_in_delta 4.0 / 104, summary["spread"], 1e-12,
                    "the spread must be the counts' interquartile range over their median"
  end

  def test_a_row_without_counts_is_spread_by_its_time
    summary = SUMMARY.of([1.0, 2.0, 3.0].map { |time| sample(nil, time: time) })

    assert_nil summary["instructions"], "a row measured without counts must carry no instruction count"
    assert_in_delta 0.5, summary["spread"], 1e-12, "a row without counts must be spread by its time"
  end

  def test_every_start_keeps_its_raw_values
    summary = SUMMARY.of([sample(1.0), sample(2.0)])

    assert_equal [1.0, 2.0], summary["samples"].map { |raw| raw["instructions"] },
                 "the summary must keep each worker start's raw values"
  end

  def test_a_reported_quantity_is_read_as_its_row_declares
    quantity = Kobako::Bench::V2::Row::Quantity
    declared = { "peak" => quantity.new(reading: :max, unit: :seconds),
                 "size" => quantity.new(reading: :median, unit: :bytes) }
    starts = [[1.0, 10.0], [5.0, 30.0], [2.0, 20.0]].map do |peak, size|
      { "quantities" => { "peak" => peak, "size" => size } }
    end
    summary = SUMMARY.of(starts, declared)

    assert_equal({ "peak" => 5.0, "size" => 20.0 }, summary["quantities"],
                 "a quantity read at its maximum must keep the largest start, one read at its median the middle one")
  end

  def test_a_quantity_no_start_could_read_stays_unread
    declared = { "resident" => Kobako::Bench::V2::Row::Quantity.new(reading: :median, unit: :bytes),
                 "cpu" => Kobako::Bench::V2::Row::Quantity.new(reading: :median, unit: :seconds) }
    starts = [0.1, 0.3, 0.2].map { |cpu| { "quantities" => { "resident" => nil, "cpu" => cpu } } }
    summary = SUMMARY.of(starts, declared)

    assert_nil summary["quantities"]["resident"], "a quantity the platform gives no value for must stay unread"
    assert_in_delta 0.2, summary["quantities"]["cpu"], 1e-12, "the quantities it could read must still be read"
  end

  def test_segments_are_the_median_of_each_segment
    summary = SUMMARY.of([1.0, 3.0, 2.0].map { |guest| sample(1.0, segments: { "guest" => guest }) })

    assert_equal({ "guest" => 2.0 }, summary["segments"], "each segment must be the median across worker starts")
  end
end
