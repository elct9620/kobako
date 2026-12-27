# frozen_string_literal: true

require "test_helper"

# The punctuation a pattern writes, in a class and out of one, that the engine
# gives a meaning of its own. Each expected value is CRuby's answer to the same
# code.
class TestRegexpClass < Minitest::Test
  include RegexpGuestHelper

  # @behavior RX-336
  def test_an_escaped_angle_bracket_is_the_bracket
    assert_equal [0, nil, nil], eval_regexp('["<b>" =~ /\<b\>/, "b" =~ /\<b/, "b" =~ /b\>/]'),
                 '\< and \> through =~ must match the brackets, not the edges of a word'
  end

  # @behavior RX-339
  def test_a_class_reads_its_punctuation_as_the_language_does
    {
      '"ab-".scan(/[a-]/)' => %w[a -], '"+,-.".scan(/[+--]/)' => %w[+ , -], '"~a".scan(/[~~]/)' => %w[~],
      '"a-.".scan(/[\w-]/)' => %w[a -], '"a&b".scan(/[a&]/)' => %w[a &], '"abc".scan(/[a-c&&b-]/)' => %w[b]
    }.each do |code, expected|
      assert_equal expected, eval_regexp(code), "#{code} must read the class's punctuation as CRuby does"
    end
  end

  # @behavior RX-353
  def test_a_bracket_right_after_an_intersection_closes_the_class
    assert_equal [nil, nil], eval_regexp('["a]"[/[a&&]]/], "a"[/[a&&]/]]'),
                 "[a&&] through a match must close at its first bracket and hold nothing"
  end

  # CRuby reads the range A-Z, leaving out the hyphen.
  # @behavior RX-361
  def test_a_hyphen_after_a_nested_class_is_a_hyphen
    assert_equal %w[- A Z x], eval_regexp('"-ABZx".scan(/[A[x]-Z]/)'),
                 "[A[x]-Z] through String#scan must hold the hyphen and no range"
  end

  # @behavior RX-340
  def test_a_set_at_the_end_of_a_range_is_refused
    ['[a-\d]', "[a-[b]]"].each do |source|
      assert_equal "RegexpError", guard_error("Regexp.new(#{source.dump})", "RegexpError"),
                   "#{source} through Regexp.new must raise RegexpError"
    end
  end

  # @behavior RX-340
  def test_a_range_ending_in_a_character_still_reads_beside_a_set
    assert_equal %w[a c 1], eval_regexp('"ac1-".scan(/[a-c\d]/)'),
                 "a range beside a shorthand through String#scan must still read"
  end
end
