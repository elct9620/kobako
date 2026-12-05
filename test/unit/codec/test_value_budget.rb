# frozen_string_literal: true

require "test_helper"

# Unit coverage of the value count a guest payload is held to before it
# decodes: every array, map, key, and element counts as one value, a str,
# bin, or ext body is one value however long, and bytes the count cannot
# frame are left for the decoder to refuse. The behaviour the count serves
# is witnessed where each decode site refuses.
class TestCodecValueBudget < Minitest::Test
  ValueBudget = Kobako::Codec::ValueBudget

  def count_refused?(bytes, limit)
    ValueBudget.assert_within(bytes.b, limit)
    false
  rescue Kobako::Codec::InvalidTypeError
    true
  end

  def test_a_map_counts_its_keys_and_values
    # {1 => 2, 3 => 4}: the map and four entries, five values.
    map = "\x82\x01\x02\x03\x04"

    assert_equal [false, true], [count_refused?(map, 5), count_refused?(map, 4)],
                 "a map must count itself, each key, and each value"
  end

  def test_a_body_counts_once_however_long
    # ["a" * 20, ext 0x00 "s", bin of 3]: the array and three values.
    payload = "\x93\xb4#{"a" * 20}\xd4\x00s\xc4\x03xyz"

    assert_equal [false, true], [count_refused?(payload, 4), count_refused?(payload, 3)],
                 "a str, ext, or bin must count as one value whatever its length"
  end

  def test_a_payload_cut_short_counts_only_what_it_holds
    # An array of three whose last element never arrives: three values.
    cut = "\x93\x01\x02"

    assert_equal [false, true], [count_refused?(cut, 3), count_refused?(cut, 2)],
                 "a payload cut short must count the values it holds and leave the rest " \
                 "for the decoder to refuse"
  end

  def test_a_claimed_count_past_the_payload_is_left_for_the_decoder
    # array32 claiming four billion elements and holding none.
    header = "\xdd\xff\xff\xff\xff"

    refute count_refused?(header, 2),
           "a container claiming elements the payload never holds must be left for the decoder"
  end

  NAN64 = "\xcb\x7f\xf8\x00\x00\x00\x00\x00\x00"
  NAN32 = "\xca\x7f\xc0\x00\x00"

  def test_each_nan_key_costs_one_value_for_each_nan_key_before_it
    # {NaN => 0, NaN => 0, NaN => 0}: seven values, and the keys after the
    # first cost 1 and 2 more.
    map = "\x83#{NAN64}\x00#{NAN32}\x00#{NAN64}\x00"

    assert_equal [false, true], [count_refused?(map, 10), count_refused?(map, 9)],
                 "a map's third NaN key must cost the two NaN keys before it as well as itself"
  end

  def test_a_key_holding_a_nan_inside_costs_as_a_nan_key
    # {[NaN] => 0, [1, NaN] => 0}: eight values, and the second key costs 1 more.
    map = "\x82\x91#{NAN64}\x00\x92\x01#{NAN64}\x00"

    assert_equal [false, true], [count_refused?(map, 9), count_refused?(map, 8)],
                 "a key holding a NaN inside an array must cost as a NaN key"
  end

  # Whether holding +bytes+ to the budget called +target+'s method +name+.
  def calls?(target, name, bytes)
    original = target.instance_method(name)
    hidden = target.private_method_defined?(name)
    called = false
    target.define_method(name) { |*args| (called = true) && original.bind_call(self, *args) }
    ValueBudget.assert_within(bytes.b, Kobako::Codec::MAX_PAYLOAD_VALUES)
    called
  ensure
    target.define_method(name, original)
    target.send(:private, name) if hidden
  end

  # Whether +bytes+ took a count to their end, rather than their size
  # proving them within the budget.
  def counted?(bytes) = calls?(ValueBudget.const_get(:Count), :run, bytes)

  # Whether every byte of +bytes+ was scanned for what could open a NaN.
  def scanned?(bytes) = calls?(ValueBudget.singleton_class, :scan_bounds_within?, bytes)

  # Whether a count of +bytes+ was so much as begun.
  def count_begun?(bytes) = calls?(ValueBudget.const_get(:Count), :initialize, bytes)

  def test_a_payload_of_a_few_kilobytes_is_read_by_neither_a_scan_nor_a_count
    # 340 times 300 as uint 16s: 1023 bytes, too few to frame NaN keys past the budget.
    payload = "\xdc\x01\x54#{"\xcd\x01\x2c" * 340}"

    assert_equal [false, false], [scanned?(payload), count_begun?(payload)],
                 "a payload too short to hold NaN keys past the budget must be judged by its size, unread"
  end

  def test_a_few_kilobytes_of_nan_keys_charging_past_the_budget_are_refused
    # 724 float 32 NaN keys, each answered by 0: 4347 bytes, the keys after the first cost 261,726 more.
    payload = "\xde\x02\xd4#{"\xca\x7f\xc0\x00\x00\x00" * 724}"

    assert count_refused?(payload, Kobako::Codec::MAX_PAYLOAD_VALUES),
           "a map of NaN keys must be charged for them however few kilobytes the payload takes"
  end

  def test_a_short_payload_of_one_long_string_needs_no_byte_scan
    # One str 32 of 100,000 bytes: a single value.
    payload = "\xdb\x00\x01\x86\xa0#{"a" * 100_000}"

    refute scanned?(payload),
           "a payload of one long string must be judged by its one value, not by reading each of its bytes"
  end

  # A payload past the few kilobytes whose every byte could open a NaN key
  # charging more than the budget.
  ITEMS = 5000

  def test_a_short_payload_whose_integers_hold_float_marker_bytes_needs_no_count
    # 5000 times 203: each a uint 8 whose body is 0xcb, a float 64 marker's byte.
    payload = "\xdc\x13\x88#{"\xcc\xcb" * ITEMS}"

    refute counted?(payload),
           "a payload no longer than the budget and holding no float must be judged by its size alone"
  end

  def test_a_short_payload_holding_floats_but_no_nan_needs_no_count
    # 5000 times 0.5 as float 64s.
    payload = "\xdc\x13\x88#{"\xcb\x3f\xe0\x00\x00\x00\x00\x00\x00" * ITEMS}"

    refute counted?(payload),
           "a payload no longer than the budget and holding no NaN must be judged by its size alone"
  end

  # Signalling NaNs of either sign and width: the least significant mantissa
  # bit set, the quiet bit clear.
  SIGNALLING_NANS = ["\xcb\x7f\xf0\x00\x00\x00\x00\x00\x01", "\xcb\xff\xf0\x00\x00\x00\x00\x00\x01",
                     "\xca\x7f\x80\x00\x01", "\xca\xff\x80\x00\x01"].freeze

  def test_a_short_payload_of_signalling_nan_keys_is_still_charged
    # Forty NaN keys, ten of each signalling NaN, each answered by 0.
    # 283 bytes and 81 values; the keys after the first cost 780 more.
    payload = "\xde\x00\x28#{SIGNALLING_NANS.map { |nan| "#{nan}\x00" * 10 }.join}"

    assert count_refused?(payload, 500),
           "a map of signalling NaN keys, negative and float 32 ones among them, must be charged " \
           "for its NaN keys however short the payload"
  end

  def test_a_nan_as_a_value_or_in_another_map_costs_nothing_more
    # [{NaN => NaN}, {NaN => 0}]: seven values, each map holding one NaN key.
    payload = "\x92\x81#{NAN64}#{NAN64}\x81#{NAN64}\x00"

    assert_equal [false, true], [count_refused?(payload, 7), count_refused?(payload, 6)],
                 "a NaN value, or a NaN key in another map, must cost no more than one value"
  end
end
