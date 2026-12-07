# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/units"

# A raw value reads in the unit that keeps it between one and a thousand.
class KobakoBenchUnitsTest < Minitest::Test
  UNITS = Kobako::Bench::Units

  # A paired value is a difference, so a part adding almost nothing can
  # average below zero; its spread is still a size.
  def test_the_spread_of_values_averaging_below_zero_is_positive
    spread = UNITS.spread([-2.0, -1.0, -3.0])

    assert_in_delta 0.5, spread, 1e-9, "a spread must be the deviation over the size of the mean, whatever its sign"
    assert_equal 1, UNITS.significant(spread), "a negative mean must still give a number of significant figures"
  end

  def test_seconds_read_in_the_unit_that_fits
    assert_equal ["12.3 µs", "881 ms", "1.50 s"], [1.23e-5, 0.881, 1.5].map { |value| UNITS.show(value, :seconds) },
                 "seconds must read in the unit that keeps three significant figures above one"
  end

  def test_a_value_rounding_to_the_next_unit_reads_in_it
    assert_equal "1.00 ms", UNITS.show(0.0009996, :seconds),
                 "a value that rounds to a thousand of one unit must read as one of the next"
  end

  def test_bytes_read_in_binary_units
    assert_equal "431 KiB", UNITS.show(431 * 1024, :bytes), "bytes must read in KiB, MiB, and GiB"
  end

  def test_a_time_reads_as_how_many_times_a_second_it_runs
    assert_equal ["2.00/s", "2.50k/s", "1.25M/s"], [0.5, 0.0004, 8e-7].map { |value| UNITS.rate(value) },
                 "a time must read as runs per second, with k and M above a thousand and a million"
  end
end
