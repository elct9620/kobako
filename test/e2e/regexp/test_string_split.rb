# frozen_string_literal: true

require "test_helper"

# String#split edge cases. A non-participating capture
# group is omitted (unlike scan, which keeps it as nil), and a zero-width match
# at the start does not emit a leading empty field, as in MRI.
class TestRegexpStringSplit < Minitest::Test
  include RegexpGuestHelper

  # @behavior RX-138
  def test_omits_non_participating_group
    assert_equal %w[a x b], eval_regexp('"axb".split(/(x)(y)?/)'),
                 "String#split must omit a non-participating capture group, not emit nil"
  end

  # @behavior RX-139
  def test_scan_keeps_non_participating_group_as_nil
    assert_equal [["x", nil]], eval_regexp('"axb".scan(/(x)(y)?/)'),
                 "String#scan must keep a non-participating group as nil (the split/scan contrast)"
  end

  # @behavior RX-140
  def test_empty_pattern_splits_into_chars_without_leading_blank
    assert_equal %w[a b c], eval_regexp('"abc".split(//)'),
                 "a zero-width pattern through String#split must not emit a leading empty field"
  end

  # @behavior RX-141
  def test_empty_pattern_respects_limit
    assert_equal %w[a bc], eval_regexp('"abc".split(//, 2)'),
                 "a zero-width split must count real splits toward a positive limit"
  end

  # @behavior RX-349
  def test_a_zero_width_match_right_after_another_splits
    assert_equal %w[a a b], eval_regexp('"aab".split(/a\K/)'),
                 "String#split must end a field at each match of a pattern that keeps what it matched"
  end

  # @behavior RX-142
  def test_keeps_legitimate_empty_field
    assert_equal ["a", "", "b"], eval_regexp('"a,,b".split(/,/)'),
                 "an empty field between two non-zero-width matches must be kept"
  end

  # @behavior RX-208
  def test_no_limit_or_a_zero_limit_drops_trailing_empty_fields
    assert_equal [%w[a b], %w[a b]], eval_regexp('["a,b,,".split(/,/), "a,b,,".split(/,/, 0)]'),
                 "String#split on a pattern with no limit or a limit of zero must drop the trailing empty fields"
  end

  # @behavior RX-333
  def test_an_empty_string_has_no_field
    assert_equal [[], [], [], []],
                 eval_regexp('["".split(/,/), "".split(/,/, 0), "".split(/,/, -1), "".split(/,/, 2)]'),
                 "an empty String split on a pattern must answer an empty Array whatever the limit"
  end

  # Each split's fields as its block took them, beside whether it answered the
  # String itself.
  SPLITS_WITH_A_BLOCK = <<~RUBY
    text = "a,b,,c,,"
    [[/,/], [/,/, -1], [/(,)/, 2], [","], []].map do |args|
      fields = []
      answer = text.split(*args) { |field| fields << field }
      [answer.equal?(text), fields == text.split(*args), fields.size]
    end + ["a,b".split(/,/) { |field| break field }]
  RUBY

  # @behavior RX-330
  def test_a_block_takes_each_field
    assert_equal [[true, true, 4], [true, true, 6], [true, true, 3], [true, true, 4], [true, true, 1], "a"],
                 eval_regexp(SPLITS_WITH_A_BLOCK),
                 "String#split with a block must hand it the fields the array would hold and answer the String"
  end

  # What stands past the first match exceeds the backtracking limit.
  FIRST_MATCH_ONLY = <<~RUBY
    text = "a" + "x" * 40
    pattern = /a|(?:x+x+)+y(?=z)/
    [text.sub(pattern, "b") == "b" + "x" * 40, text.split(pattern, 2) == ["", "x" * 40],
     text.scan(pattern) { |match| break match },
     begin; text.gsub(pattern, "b"); rescue RegexpError; "refused"; end]
  RUBY

  # @behavior RX-329
  def test_a_method_searches_no_further_than_it_needs
    assert_equal [true, true, "a", "refused"], eval_regexp(FIRST_MATCH_ONLY),
                 "String#sub, #split with a limit, and #scan left at its first match must not search past it, " \
                 "where the pattern exceeds its backtracking limit as #gsub finds out"
  end

  # @behavior RX-329
  def test_single_substitutions_over_many_matches_hold_one
    sandbox = Kobako::Sandbox.new(wasm_path: REGEXP_WASM, memory_limit: 2 << 20)
    assert_equal 2_000, sandbox.eval("t = 'word ' * 2_000; count = 0; count += 1 while t.sub!(/w/, 'x'); count").value,
                 "a loop of String#sub! over 10 KB of 2000 matches must finish within a 2 MiB memory_limit"
  end
end
