# frozen_string_literal: true

require "test_helper"

# Match backref globals contract. kobako-regexp sets
# $~ / $1..$9 / $& / $` / $' after each successful match within an
# invocation, and refreshes them on every iteration of a gsub block.
class TestRegexpMatchGlobals < Minitest::Test
  include RegexpGuestHelper

  # @behavior RX-030
  def test_numbered_group_global
    assert_equal "12", eval_regexp('"a12" =~ /(\d+)/; $1'),
                 "$1 holds the first capture after a successful match"
  end

  # @behavior RX-031
  def test_match_data_global
    assert_equal "12", eval_regexp('"a12" =~ /(\d+)/; $~[0]'),
                 "$~ holds the MatchData after a successful match"
  end

  # @behavior RX-032
  def test_whole_match_global
    assert_equal "12", eval_regexp('"a12" =~ /\d+/; $&'),
                 "$& holds the whole matched substring"
  end

  # @behavior RX-033
  def test_pre_and_post_match_globals
    assert_equal %w[xa y], eval_regexp('"xa12y" =~ /\d+/; [$`, $\']'),
                 "$` and $' hold the text before and after the match"
  end

  # $+ holds the last capture group that participated (MRI semantics): the
  # highest-numbered non-nil group, or nil when the pattern has no groups.
  # @behavior RX-034
  def test_last_group_global_is_highest_capture
    assert_equal "b", eval_regexp('"a1b" =~ /(\d)(\w)/; $+'),
                 "$+ holds the last capture group that matched"
  end

  # @behavior RX-035
  def test_last_group_global_is_nil_without_groups
    assert_nil eval_regexp('"abc" =~ /b/; $+'),
               "$+ is nil when the pattern has no capture groups"
  end

  # @behavior RX-187 RX-188
  # The miss comes after a hit, so a global the miss forgot to clear would
  # still hold the hit's value.
  def test_a_match_that_finds_nothing_clears_every_match_global
    assert_equal [nil, nil, nil, nil, nil],
                 eval_regexp('"abc" =~ /(b)/; "xyz" =~ /(b)/; [$~, $1, $&, $`, $\']'),
                 "a match finding nothing after one that found something must clear $~, the " \
                 "numbered globals and the special globals"
  end

  # $1 inside a gsub block refreshes to each iteration's capture rather than
  # staying pinned to the first match.
  # @behavior RX-036
  def test_dollar1_refreshes_per_gsub_iteration
    assert_equal "a1!b2!", eval_regexp('"a1b2".gsub(/(\d)/){ $1 + "!" }'),
                 "$1 inside a gsub block refreshes to each iteration's capture"
  end

  # Regexp.last_match tracks $~ in lock-step (MRI keeps them equal); the
  # writer lets a caller save and restore the match around an inner match.
  # @behavior RX-037
  def test_last_match_returns_the_most_recent_match
    assert_equal "12", eval_regexp('"ab12" =~ /\d+/; Regexp.last_match[0]'),
                 "Regexp.last_match returns the MatchData of the most recent match"
  end

  # @behavior RX-037
  def test_last_match_answers_a_group_of_the_most_recent_match
    assert_equal ["12", "2", "2", nil, nil],
                 eval_regexp('"ab12" =~ /\d(?<last>\d)/; ' \
                             "groups = [0, 1, :last, 5].map { |group| Regexp.last_match(group) }; " \
                             '"ab" =~ /\d/; groups << Regexp.last_match(1)'),
                 "Regexp.last_match with a group must answer that capture, and nil where nothing matched"
  end

  # @behavior RX-038
  def test_last_match_is_nil_before_any_match
    assert_nil eval_regexp("Regexp.last_match"),
               "Regexp.last_match is nil before any match has run"
  end

  # @behavior RX-039
  def test_last_match_assignment_round_trips_saved_match
    assert_equal "x",
                 eval_regexp('"x" =~ /x/; m = Regexp.last_match; "yy" =~ /y/; ' \
                             "Regexp.last_match = m; Regexp.last_match[0]"),
                 "Regexp.last_match= restores a previously saved match"
  end

  # The numbered globals are views of $~, so a saved-then-restored match must
  # carry $1 with it — not leave it pinned to the intervening match.
  # @behavior RX-040
  def test_last_match_assignment_refreshes_numbered_globals
    assert_equal "x",
                 eval_regexp('"x" =~ /(x)/; m = Regexp.last_match; "yy" =~ /(y)/; ' \
                             "Regexp.last_match = m; $1"),
                 "$1 follows Regexp.last_match= so the numbered globals stay views of $~"
  end

  # mruby stores $~ as a plain variable, so only the setter refreshes its views.
  # @behavior RX-292
  def test_direct_match_global_assignment_leaves_numbered_globals
    assert_equal %w[x y],
                 eval_regexp('"x" =~ /(x)/; m = $~; "yy" =~ /(y)/; $~ = m; [$~[1], $1]'),
                 "$~ = m through a direct assignment must leave $1 on the later match"
  end

  # Clearing $~ to nil clears its views too; $1 must not survive the reset.
  # @behavior RX-041
  def test_last_match_assignment_to_nil_clears_numbered_globals
    assert_nil eval_regexp('"a1" =~ /(\d)/; Regexp.last_match = nil; $1'),
               "Regexp.last_match = nil clears the numbered globals along with $~"
  end
end
