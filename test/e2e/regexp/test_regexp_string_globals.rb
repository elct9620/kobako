# frozen_string_literal: true

require "test_helper"

# What the match globals hold across the String methods that find every match
# at once. Each expected value is MRI's answer to the same guest code.
class TestRegexpStringGlobals < Minitest::Test
  include RegexpGuestHelper

  # @behavior RX-263
  def test_a_substitution_block_reads_a_capture_by_name
    assert_equal "fOO", eval_regexp('"foo".gsub(/(?<x>o)/) { $~[:x].upcase }'),
                 "a capture name through $~ in a String#gsub block must read that match's group"
    assert_equal 'f["x"]o', eval_regexp('"foo".sub(/(?<x>o)/) { $~.names.inspect }'),
                 "$~.names in a String#sub block must list the pattern's names"
  end

  # @behavior RX-263
  def test_a_substitution_block_reads_a_shared_name_by_the_group_that_took_part
    assert_equal "AB", eval_regexp('"ab".gsub(/(?<n>a)|(?<n>b)/) { $~[:n].upcase }'),
                 "a shared name through $~ in a String#gsub block must read the alternative each match took"
  end

  # @behavior RX-264
  def test_a_scan_block_reads_the_match_globals_of_each_match
    assert_equal %w[o o], eval_regexp('r = []; "foo".scan(/(o)/) { r << $1 }; r'),
                 "$1 in a String#scan block must hold that iteration's capture"
    assert_equal [1, 2], eval_regexp('r = []; "foo".scan(/o/) { r << $~.begin(0) }; r'),
                 "$~ in a String#scan block must be that iteration's match"
    assert_equal %w[o o], eval_regexp('r = []; "foo".scan(/(?<x>o)/) { r << $~[:x] }; r'),
                 "a capture name through $~ in a String#scan block must read that iteration's group"
  end

  # @behavior RX-265
  def test_scanning_and_global_substitution_leave_the_last_match
    assert_equal 2, eval_regexp('"foo".scan(/o/); $~.begin(0)'),
                 "$~ after String#scan must be the last match"
    assert_equal 2, eval_regexp('"foo".gsub(/o/, "y"); $~.begin(0)'),
                 "$~ after String#gsub with a replacement must be the last match"
    assert_equal "o", eval_regexp('"foo".gsub(/(?<x>o)/, "y"); $~[:x]'),
                 "$~ after String#gsub must still read captures by name"
    assert_equal "o", eval_regexp('"foo".gsub("o", "y"); $~[0]'),
                 "$~ after String#gsub with a String pattern must be the last match"
  end

  # @behavior RX-266
  def test_single_substitution_leaves_its_match
    assert_equal 1, eval_regexp('"foo".sub(/o/, "y"); $~.begin(0)'),
                 "$~ after String#sub must be the match it replaced"
    assert_equal "o", eval_regexp('s = "foo"; s.sub!(/o/, "y"); $~[0]'),
                 "$~ after String#sub! must be the match it replaced"
  end

  # @behavior RX-267
  def test_a_method_that_found_nothing_clears_the_last_match
    %w[scan(/z/) gsub(/z/,"y") sub(/z/,"y")].each do |call|
      assert_nil eval_regexp(%("x" =~ /x/; "foo".#{call}; $~)),
                 "String##{call} finding nothing must clear $~"
    end
  end

  # gsub and scan end by settling on their own last match; sub sets its match
  # once before its block, so a match inside that block stays.
  # @behavior RX-268
  def test_a_match_inside_a_block_stays_only_after_a_single_substitution
    assert_equal "o", eval_regexp('"foo".gsub(/o/) { "x" =~ /x/; "y" }; $~[0]'),
                 "a match inside a String#gsub block must give way to gsub's last match afterwards"
    assert_equal "o", eval_regexp('"foo".scan(/o/) { "x" =~ /x/ }; $~[0]'),
                 "a match inside a String#scan block must give way to scan's last match afterwards"
    assert_equal "x", eval_regexp('"foo".sub(/o/) { "x" =~ /x/; "y" }; $~[0]'),
                 "a match inside a String#sub block must remain as $~ afterwards"
  end

  # @behavior RX-269
  def test_splitting_leaves_what_its_last_search_found
    assert_nil eval_regexp('"x" =~ /x/; "a1b2c".split(/\d/); $~'),
               "$~ after String#split searched to the end must be nil"
    assert_equal "1", eval_regexp('"x" =~ /x/; "a1b2c".split(/\d/, 2); $~[0]'),
                 "$~ after String#split stopped at its limit must be the last split"
    assert_equal %w[x x], eval_regexp('"x" =~ /x/; ["a b".split(/ /) && $~[0], "ab".split(//) && $~[0]]'),
                 "String#split by / / or // must leave $~ as it was"
  end

  # @behavior RX-344
  def test_a_split_block_reads_the_match_that_ended_its_field
    assert_equal [%w[a 1], %w[b 2], ["c", nil]],
                 eval_regexp('r = []; "a1b2c".split(/\d/) { |f| r << [f, $~ && $~[0]] }; r'),
                 "$~ in a String#split block must be the match after its field, and nil for the last"
  end

  # @behavior RX-345
  def test_a_match_with_nothing_to_search_clears_the_match_globals
    ["/a/ =~ nil", "/a/.match(nil)", "/a/ === 1", '/a/.match("a", 9)', '"a".index(/a/, 9)'].each do |call|
      assert_equal [nil] * 3, eval_regexp(%("5" =~ /(\\d)/; #{call}; [$~, $1, $&])),
                   "#{call} must clear $~, $1, and $& of an earlier match"
    end
  end

  # @behavior RX-346
  def test_substituting_in_place_leaves_the_match_it_replaced
    assert_equal %w[xx b], eval_regexp('s = "ab"; [s.gsub!(/[ab]/, "x") && s, $~[0]]'),
                 "String#gsub! must change the String and leave $~ at the last match it replaced"
    assert_equal %w[bb a], eval_regexp('s = "ab"; [s.sub!(/[ab]/, "b") && s, $~[0]]'),
                 "String#sub! must change the String and leave $~ at the match it replaced"
    assert_equal [nil, nil, "ab"], eval_regexp('s = "ab"; [s.gsub!(/x/, ""), s.sub!(/x/, ""), s]'),
                 "String#gsub! and String#sub! must answer nil and change nothing where nothing matches"
  end

  MANY_MATCHES = <<~RUBY
    text = "lorem ipsum dolor 12, " * 4_600
    upcased = text.gsub(/[a-z]+/) { |word| word.upcase }
    letters = 0
    text.scan(/[a-z]+/) { |word| letters += word.size }
    turns = 0
    raised = begin
      text.gsub(/[a-z]+/) { |word| (turns += 1) == 9_000 ? raise(ArgumentError, "at \#{word}") : word }
    rescue ArgumentError => e
      GC.start
      e.message
    end
    [upcased == "LOREM IPSUM DOLOR 12, " * 4_600, letters, raised, $~.pre_match.size, $`.size + $&.size + $'.size]
  RUBY

  # @behavior RX-328
  def test_a_block_over_many_matches_holds_what_one_takes
    assert_equal [true, 69_000, "at dolor", 65_990, 101_200], eval_regexp(MANY_MATCHES),
                 "String#gsub and String#scan with a block over 100 KB of short words must finish within the " \
                 "default memory_limit, and an exception a block raises must reach the script with $~ at its match"
  end
end
