# frozen_string_literal: true

require "test_helper"

# Where a line starts and a text ends, which the engine reads otherwise around
# a final newline. Each expected value is CRuby's answer to the same code.
class TestRegexpAnchor < Minitest::Test
  include RegexpGuestHelper

  # @behavior RX-334
  def test_no_line_starts_after_a_final_newline
    {
      '["a\n", "a\n\n", "a\nb\n", "\n", ""].map { |text| text.scan(/^/).size }' => [1, 2, 2, 1, 1],
      '"a\nb\n".gsub(/^/, "> ")' => "> a\n> b\n",
      '["a\n" =~ /^\z/, "" =~ /^\z/, "a\n" =~ /\n^/, "a\nb" =~ /\n^/]' => [nil, 0, nil, 1]
    }.each do |code, expected|
      assert_equal expected, eval_regexp(code), "#{code} must start no line after the final newline"
    end
  end

  # A look-around reads past the match, so the end of the match alone cannot
  # tell whether it asked for a line there.
  # @behavior RX-334
  def test_no_line_starts_after_a_final_newline_inside_a_look_around
    assert_equal [nil, 0, 1, nil],
                 eval_regexp('["a\n" =~ /a(?=\n^)/, "a\nb" =~ /a(?=\n^)/, "a\n" =~ /\n(?!^)/, "a\nb" =~ /\n(?!^)/]'),
                 "a line start in a look-around through =~ must not match after the final newline"
  end

  # @behavior RX-364
  def test_lines_are_matched_to_a_final_newline_without_backtracking
    code = 'text = "> some quoted text here\n" * 6_250;[text[/(?:^> .*\n)+/].size, text =~ /\A(?:^>[ ]\w+ .*\n)+\z/]'

    assert_equal [150_000, 0], eval_regexp(code),
                 "a repeated line over 150 KB of lines must match them all within the default memory_limit"
  end

  # CRuby answers 79,998 to the last.
  # @behavior RX-367
  def test_a_long_match_up_to_a_final_newline_stands_as_found
    {
      '("l\n" * 40_000)[/(?:^.*\n?)+/].size' => 80_000,
      '[3, 40_000].map { |lines| ("l\n" * lines)[/(?:l\n)*^/].size }' => [4, 80_000]
    }.each do |code, expected|
      assert_equal expected, eval_regexp(code), "#{code} must answer within the default memory_limit"
    end
  end

  # @behavior RX-335
  def test_the_end_anchor_passes_over_one_final_newline
    assert_equal [0, 0, nil, 2],
                 eval_regexp('["a" =~ /a\Z/, "a\n" =~ /a\Z/, "a\n\n" =~ /a\Z/, "a\n\n" =~ /\Z/]'),
                 '\Z through =~ must match before the last newline alone'
  end
end
