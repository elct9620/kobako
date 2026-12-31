# frozen_string_literal: true

require "test_helper"

# The MatchData readers that answer about the match as a whole: its text,
# its size under either name, the subject it came from, and its copies.
class TestRegexpMatchDataReaders < Minitest::Test
  include RegexpGuestHelper

  MATCH = 'm = /(b)(c)/.match("abcd")'

  # @behavior RX-202
  def test_to_s_answers_the_whole_match
    assert_equal "bc", eval_regexp("#{MATCH}; m.to_s"),
                 "MatchData#to_s must answer the whole match"
  end

  # @behavior RX-203
  def test_length_counts_as_size_does
    assert_equal [3, 3], eval_regexp("#{MATCH}; [m.length, m.size]"),
                 "MatchData#length must count the same as #size"
  end

  # @behavior RX-213
  def test_regexp_answers_the_pattern_that_matched
    assert_equal ["(b)(c)", 4], eval_regexp('m = /(b)(c)/m.match("abcd"); [m.regexp.source, m.regexp.options]'),
                 "MatchData#regexp must answer the pattern that matched, flags included"
  end

  # @behavior RX-204
  def test_string_answers_the_subject
    assert_equal "abcd", eval_regexp("#{MATCH}; m.string"),
                 "MatchData#string must answer the subject the pattern was matched against"
  end

  # @behavior RX-365
  def test_inspect_reads_each_group_beside_its_number_or_name
    code = '[/(x)(y)?/.match("xz"), /(?<a>x)(?<b>y)?/.match("xz"), /x/.match("x")].map(&:inspect)'

    assert_equal ['#<MatchData "x" 1:"x" 2:nil>', '#<MatchData "x" a:"x" b:nil>', '#<MatchData "x">'],
                 eval_regexp(code),
                 "MatchData#inspect must read the whole match, then each capture beside its number or name (MRI)"
  end

  # @behavior RX-366
  def test_matches_are_equal_by_pattern_text_and_offsets
    code = 'm = /(x)/.match("xzx"); ' \
           '[/(x)/.match("xzx"), m.dup, /(x)/.match("xz"), /(x)/i.match("xzx"), /(x)/.match("xzx", 1), 1].' \
           "map { |other| m == other }"

    assert_equal [true, true, false, false, false, false], eval_regexp(code),
                 "MatchData#== must hold for the same pattern, text, and offsets, and for nothing else (MRI)"
  end

  # @behavior RX-366
  def test_equal_matches_are_one_hash_key
    code = 'm = /(x)(y)?/.match("xzx"); ' \
           '[/(x)(y)?/.match("xzx"), /(x)(y)?/.match("xz"), /(x)(y)?/.match("xzx", 1)].' \
           "map { |other| [m.eql?(other), { m => 1 }[other]] }"

    assert_equal [[true, 1], [false, nil], [false, nil]], eval_regexp(code),
                 "a Hash keyed by a MatchData must answer for an equal one, and MatchData#eql? as #== does (MRI)"
  end

  # @behavior RX-205
  def test_clone_carries_the_same_snapshot_as_dup
    assert_equal true, eval_regexp("#{MATCH}; c = m.clone; d = m.dup; c.to_a == d.to_a && c.offset(1) == d.offset(1)"),
                 "MatchData#clone must carry the same snapshot as #dup"
  end

  # @behavior RX-354
  def test_kept_matches_share_the_text_they_matched
    code = 'text = "ab" * 512_000; matches = (0...6).map { |at| text.match(/b/, at * 100) }; text[1] = "x"; ' \
           "matches.map { |m| [m.begin(0), m[0], m.pre_match.size, m.post_match.size] } << matches[0].dup.string[0, 4]"
    expected = (0...6).map { |at| [(at * 100) + 1, "b", (at * 100) + 1, 1_023_998 - (at * 100)] }
    assert_equal expected << "abab", eval_regexp(code),
                 "six kept MatchData over a 1000 KB String must fit the default memory_limit and read it as matched"
  end

  # @behavior RX-362
  def test_a_match_keeps_every_group_while_memory_is_full_of_garbage
    [380, 416, 440].each do |turns|
      code = "text = 'key: ' + 'foo = bar(12) + 3; ' * #{turns}; lost = 0; " \
             '1500.times { lost += 1 unless text =~ /\A(\w+): (.*)\z/m && $2 }; lost'

      assert_equal 0, Kobako::Sandbox.new(wasm_path: REGEXP_WASM, memory_limit: 4 << 20).eval(code).value,
                   "$2 of 1500 matches over #{turns * 19} bytes under a 4 MiB memory_limit must hold its text"
    end
  end
end
