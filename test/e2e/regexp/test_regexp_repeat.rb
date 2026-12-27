# frozen_string_literal: true

require "test_helper"

# What a quantifier reaches for: the mark that modifies it, and what a group it
# repeats leaves captured.
class TestRegexpRepeat < Minitest::Test
  include RegexpGuestHelper

  # @behavior RX-341
  def test_a_blank_parts_a_quantifier_from_the_mark_after_it
    {
      '/a+ ?/x.match("aaa")' => %w[aaa], '/a{1,2} ?/x.match("aaa")' => %w[aa],
      '/a+?/x.match("aaa")' => %w[a], '/a+(?#c)?/.match("aaa")' => %w[a], "/a+#c\n?/x.match('aaa')" => %w[a]
    }.each do |code, expected|
      assert_equal expected, eval_regexp("#{code}.to_a"),
                   "#{code} must read the mark as a quantifier of its own only past a blank"
    end
  end

  # CRuby takes one more, empty pass and answers "" for each capture.
  # @behavior RX-342
  def test_a_repeated_group_keeps_its_last_pass_that_took_text
    assert_equal [%w[aa aa], %w[aab aa]], eval_regexp('[/(a*)*/, /(a*)*b/].map { |r| r.match("aab").to_a }'),
                 "a repeated group through a match must capture the last text it took"
  end
end
