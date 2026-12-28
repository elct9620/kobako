# frozen_string_literal: true

require "test_helper"

# gsub / sub replacement-string semantics. A String replacement expands
# backreferences (\0..\9 and \k<name>) against each match; a Hash replacement
# looks each whole match up as a key. Block forms live in
# test_string_methods.rb / test_match_globals.rb.
class TestRegexpStringSubstitution < Minitest::Test
  include RegexpGuestHelper

  # @behavior RX-143
  def test_gsub_expands_numbered_backreferences
    assert_equal "1a2b", eval_regexp('"a1b2".gsub(/([a-z])(\d)/, \'\2\1\')'),
                 "String#gsub expands numbered backreferences in the replacement string"
  end

  # @behavior RX-144
  def test_gsub_expands_named_backreference
    assert_equal "a[1]", eval_regexp('"a1".gsub(/(?<c>\d)/, \'[\k<c>]\')'),
                 "String#gsub expands a \\k<name> named backreference in the replacement"
  end

  # @behavior RX-145
  def test_sub_expands_backreferences
    assert_equal "world hello", eval_regexp('"hello world".sub(/(\w+) (\w+)/, \'\2 \1\')'),
                 "String#sub expands backreferences in the replacement string"
  end

  # @behavior RX-146
  def test_gsub_with_hash_replacement
    assert_equal "h311o", eval_regexp('"hello".gsub(/[el]/, { "e" => "3", "l" => "1" })'),
                 "String#gsub with a Hash replacement substitutes each whole match's mapped value"
  end

  # @behavior RX-147
  def test_gsub_keeps_unrecognised_escape_literally
    assert_equal "\\z", eval_regexp('"a".gsub(/a/, \'\z\')'),
                 "String#gsub keeps an unrecognised \\x escape as its two literal characters"
  end

  # @behavior RX-332
  def test_a_replacement_writes_the_match_and_the_text_around_it
    replacement = "'<\\\\`|\\\\&|\\\\\\'>'"

    assert_equal ["he<he|l|lo>lo", "he<he|l|lo><hel|l|o>o", "he<he|l|lo>lo"],
                 eval_regexp("['hello'.sub(/l/, #{replacement}), 'hello'.gsub(/l/, #{replacement}), " \
                             "'hello'.sub('l', #{replacement})]"),
                 "a replacement must write the text before the match, the match, and the text after it"
  end

  # @behavior RX-148
  def test_gsub_undefined_named_backreference_raises_index_error
    assert_equal "IndexError", guard_error('"a1".gsub(/\d/, \'\k<x>\')', "IndexError"),
                 "an undefined \\k<name> backreference raises IndexError"
  end

  # @behavior RX-149
  def test_gsub_refuses_a_named_backreference_never_closed
    assert_equal "RuntimeError", guard_error('"a1".gsub(/\d/, \'\k<x\')', "RuntimeError"),
                 "a \\k< with no > in a String#gsub replacement must raise RuntimeError"
    assert_equal "a\\kx", eval_regexp('"a1".gsub(/\d/, \'\kx\')'),
                 "a \\k with no < in a String#gsub replacement must stay as it was written"
  end

  # @behavior RX-347
  def test_a_numbered_backreference_beside_a_named_group_inserts_nothing
    assert_equal "[]", eval_regexp('"ab".gsub(/(?<x>a)b/, \'[\1]\')'),
                 "\\1 in a String#gsub replacement must insert nothing where the pattern names a group"
  end

  # @behavior RX-348
  def test_the_last_group_backreference_expands
    assert_equal ["<a><b>", "<>b"], eval_regexp('["ab".gsub(/(a)|(b)/, \'<\+>\'), "ab".sub(/a/, \'<\+>\')]'),
                 "\\+ in a replacement must insert the last group that took part, or nothing for none"
  end

  # @behavior RX-150
  def test_gsub_zero_backreference_inserts_whole_match
    assert_equal "[a]b", eval_regexp('"ab".gsub(/a/, \'[\0]\')'),
                 "the \\0 backreference inserts the whole match"
  end

  # @behavior RX-151
  def test_gsub_replacement_argument_wins_over_block
    assert_equal "aX", eval_regexp('"a1".gsub(/\d/, "X"){ "Y" }'),
                 "a replacement argument takes precedence over a block, as MRI does"
  end

  # @behavior RX-206
  def test_sub_with_hash_replacement_replaces_only_the_first_match
    assert_equal "h3llo", eval_regexp('"hello".sub(/[el]/, { "e" => "3", "l" => "1" })'),
                 "String#sub with a Hash replacement must replace the first match with the value it maps to"
  end

  # The replacement below is two backslashes in guest source, which a
  # replacement reads as one escaped backslash.
  DOUBLED_BACKSLASH = <<~'RUBY'
    "a-b".sub(/-/, "\\\\")
  RUBY

  # @behavior RX-207
  def test_a_doubled_backslash_writes_one_literal_backslash
    assert_equal "a\\b", eval_regexp(DOUBLED_BACKSLASH),
                 "a doubled backslash in a String#sub replacement must write one literal backslash"
  end

  # mruby holds 1,048,574 bytes at most.
  # @behavior RX-368
  def test_a_substitution_answers_up_to_the_longest_string
    {
      '("a" * 1_048_573 + "x").gsub(/x/, "b")' => 1_048_574, '("a" * 1_048_573 + "x").sub(/x/, "b")' => 1_048_574,
      '("a" * 300_000).gsub(/a/, "bb")' => 600_000
    }.each do |code, size|
      assert_equal size, eval_regexp("#{code}.size"), "#{code} must answer all #{size} bytes"
    end
    error = assert_raises(Kobako::SandboxError) { eval_regexp('("a" * 600_000).gsub(/a/, "bb")') }
    assert_match(/string too long/, error.message,
                 "a String#gsub answer of 1,200,000 bytes must be refused as too long")
  end

  # CRuby falls back to the object's default description when #to_s answers
  # something other than a String, rather than refusing the substitution.
  UNRENDERABLE_REPLACEMENT = <<~RUBY
    class Opaque; def to_s = 1; end
    value = Opaque.new
    ["a".gsub(/a/) { value }, "a".gsub(/a/, "a" => value)]
  RUBY

  # @behavior RX-237
  def test_a_replacement_rendering_as_no_text_is_described_instead
    results = eval_regexp(UNRENDERABLE_REPLACEMENT)

    assert(results.all? { |r| r.start_with?("#<Opaque") },
           "a String#gsub block or Hash answering a value whose #to_s is no String must write " \
           "that value's default description, got #{results.inspect}")
  end
end
