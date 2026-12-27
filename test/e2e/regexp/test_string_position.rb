# frozen_string_literal: true

require "test_helper"

# How a String's pattern search reads its position and a pattern split reads
# its limit: as the language reads an Integer, so a Float counts by its whole
# part and anything else is refused rather than read as zero.
class TestRegexpStringPosition < Minitest::Test
  include RegexpGuestHelper

  # 1.9 searches from byte 1 and limits the split to one field, where reading
  # it as zero would search from the start and split without a limit.
  # @behavior RX-250
  def test_search_position_and_split_limit_read_as_an_integer
    refusals = ['"ab".index(/b/, "1")', '"ab".index(/b/, nil)', '"a,b".split(/,/, "1")', '"a,b".split(/,/, nil)']

    assert_equal [[nil, ["a,b"]], ["TypeError"] * refusals.size],
                 [eval_regexp('["ab".index(/a/, 1.9), "a,b".split(/,/, 1.9)]'),
                  refusals.map { |code| guard_error(code, "TypeError") }],
                 "String#index from and String#split up to a Float through Sandbox#eval must count its " \
                 "whole part, and a String or nil must raise TypeError"
  end

  # @behavior RX-331
  def test_a_search_from_a_position_reads_what_stands_before_it
    assert_equal [nil, nil, 3, nil], eval_regexp('["foo bar".index(/^b/, 4), "aXbX".index(/\AX/, 1), ' \
                                                 '"foobar".index(/(?<=foo)bar/, 3), "foobar".index(/(?<!foo)bar/, 3)]'),
                 "String#index from a position must let an anchor and a look-behind read the text before it"
    assert_equal [4, "abca", "c"], eval_regexp('"abcabc".index(/b/, 2); [$~.begin(0), $`, $~.post_match]'),
                 "String#index from a position must leave a last match whose offsets are the whole String's"
  end
end
