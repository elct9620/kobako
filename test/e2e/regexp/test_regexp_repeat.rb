# frozen_string_literal: true

require "test_helper"

# What a quantifier reaches for: the mark that modifies it, and what a group it
# repeats leaves captured.
class TestRegexpRepeat < Minitest::Test
  include RegexpGuestHelper

  # Each start walks every "a" left, so the match takes many times the deadline.
  # @behavior RX-218
  def test_a_deadline_interrupts_a_match_still_running
    sandbox = Kobako::Sandbox.new(wasm_path: REGEXP_WASM, timeout: 0.2)

    assert_raises(Kobako::TimeoutError, "a match past the Sandbox's timeout: must raise Kobako::TimeoutError") do
      sandbox.eval('/(?:a++b|a++.)+c/.match?("a" * 100_000)')
    end
  end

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

  # CRuby answers "a", "1", and "a".
  # @behavior RX-351
  def test_a_repeat_goes_on_past_a_pass_that_takes_nothing
    { '"ab"[/(?:a?|b)+/]' => "ab", '"1,2;"[/(?:\d*|,)*/]' => "1,2", '"ab"[/(a?|b)+/]' => "ab" }
      .each do |code, expected|
        assert_equal expected, eval_regexp(code), "#{code} must take the later choice where the earlier takes nothing"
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

  # @behavior RX-363
  def test_a_repeat_over_what_may_take_nothing_matches_without_backtracking
    {
      '(%(") + "a" * 5_000)[/"(?:[^"]*|\\\\.)*"|\S+/].size' => 5_001,
      '(%(") + "a" * 900_000 + %("))[/"(?:[^"]*|\\\\.)*"/].size' => 900_002
    }.each do |code, size|
      assert_equal size, eval_regexp(code), "#{code} must match as CRuby does, rather than raise or pass the memory"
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
