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

  # @behavior RX-351
  def test_a_repeat_ends_at_a_pass_that_takes_nothing
    {
      '"ab"[/(?:a?|b)+/]' => "a", '"1,2;"[/(?:\d*|,)*/]' => "1", '"ab"[/(?:a??)+/]' => "",
      '"ab"[/(a?|b)+/]' => "a", '"ab"[/(?:b|a?)+/]' => "ab", '"aab"[/(?:(?:a|\b)|b)+b/]' => "aab"
    }.each do |code, expected|
      assert_equal expected, eval_regexp(code),
                   "#{code} must end its repeat at the first pass that takes nothing, as CRuby does"
    end
  end

  # @behavior RX-363
  def test_a_repeat_over_what_may_take_nothing_fails_without_backtracking
    [
      '(%(") + "a" * 5_000) =~ /"(?:[^"]*|\\\\.)*"/', '("foo-bar-" * 500 + "!") =~ /\A(?:\w*|-)*\z/',
      '("foo-bar-" * 500 + "!").match?(/\A(?:\w*|-)*\z/) || nil'
    ].each do |code|
      assert_nil eval_regexp(code), "#{code} must answer no match, as CRuby does, rather than raise RegexpError"
    end
  end

  # @behavior RX-358
  def test_a_quantifier_repeats_what_takes_no_text
    {
      "/(?:)+a/" => %w[a], "/(?i:){2}a/" => %w[a], "/(?:(?:)*)+a/" => %w[a], '/\G+a/' => %w[a], '/\K*a/' => %w[a],
      "/(?:(?!b)){2}a/" => %w[a], '/(?:\G)*?a/' => %w[a],
      "/(?=(a)){0}a/" => ["a", nil], "/(?=(a)){1}a/" => %w[a a]
    }.each do |code, expected|
      assert_equal expected, eval_regexp("#{code}.match('a').to_a"),
                   "#{code} through a match must repeat what takes no text, as CRuby does"
    end
  end

  # CRuby answers nil to the longer one.
  # @behavior RX-352
  def test_an_open_interval_counts_its_passes
    ['(?:\b|ab){2,}c', '(?:\b|ab|cdefghijklm|cdefghijklmn){2,}c'].each do |source|
      assert_equal "abc", eval_regexp("\"abc\"[/#{source}/]"),
                   "/#{source}/ must take its two passes whatever the length of the group"
    end
  end
end
