# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/v2/units"

# A raw value reads in the unit that keeps it between one and a thousand.
class KobakoBenchV2UnitsTest < Minitest::Test
  UNITS = Kobako::Bench::V2::Units

  def test_seconds_read_in_the_unit_that_fits
    assert_equal ["12.3 µs", "881 ms", "1.50 s"], [1.23e-5, 0.881, 1.5].map { |value| UNITS.show(value, :seconds) },
                 "seconds must read in the unit that keeps three significant figures above one"
  end

  def test_a_value_rounding_to_the_next_unit_reads_in_it
    assert_equal "1.00 ms", UNITS.show(0.0009996, :seconds),
                 "a value that rounds to a thousand of one unit must read as one of the next"
  end

  def test_a_value_the_platform_could_not_read_shows_as_a_dash
    assert_equal "—", UNITS.show(nil, :bytes), "a quantity a platform gives no value for must show as a dash"
  end

  def test_bytes_read_in_binary_units
    assert_equal "431 KiB", UNITS.show(431 * 1024, :bytes), "bytes must read in KiB, MiB, and GiB"
  end
end
