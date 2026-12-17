# frozen_string_literal: true

require "test_helper"

# How a pattern that cannot compile, or a match that cannot be bounded,
# surfaces. The witness for the ceiling is a shape MRI cannot answer either,
# so the tests pin the contract rather than the engine version's threshold.
class TestRegexpPatternErrors < Minitest::Test
  include RegexpGuestHelper

  # An unbalanced pattern fails to compile; the guest RegexpError surfaces to
  # the host as SandboxError.
  # @behavior RX-076
  def test_invalid_pattern_raises_sandbox_error
    assert_raises(Kobako::SandboxError,
                  "an invalid pattern surfaces a guest RegexpError as SandboxError") do
      eval_regexp('Regexp.new("(")')
    end
  end

  # @behavior RX-186
  def test_a_pattern_that_cannot_compile_is_rescuable_in_the_guest
    assert_equal "RegexpError", guard_error('Regexp.new("(")', "RegexpError"),
                 "a pattern that cannot compile through Regexp.new must raise RegexpError where " \
                 "guest code can rescue it"
  end

  # A catastrophic-backtracking shape answers as MRI does over a short subject.
  # The engine backtracks a repeat a backreference reads as written, so a
  # longer subject reaches the backtracking ceiling where MRI still answers.
  # @behavior RX-077
  def test_catastrophic_backtracking_answers_no_match_like_mri
    assert_nil eval_regexp('/(a+)+\1$/.match("a" * 16 + "!")'),
               "a nested-quantifier backreference through Regexp#match over a short subject must answer nil, " \
               "as MRI does"
  end

  # The witness leaves MRI running for over three minutes without an answer,
  # so reaching the ceiling costs nothing MRI could have delivered. Left
  # uncaught, that guest RegexpError surfaces to the host as SandboxError just
  # as a compile-time one does.
  # @behavior RX-078
  def test_unbounded_match_raises_sandbox_error
    assert_raises(Kobako::SandboxError,
                  "a match MRI cannot answer either surfaces a guest RegexpError as SandboxError") do
      eval_regexp('/(a|aa|aaa)+\1$/.match("a" * 40 + "!")')
    end
  end

  # The RegexpError diagnostic quotes the pattern; quoting the subject instead
  # would mislabel user data as the invalid expression.
  # @behavior RX-079 RX-080 RX-176
  def test_match_time_engine_error_names_the_pattern
    message = eval_regexp('begin; /(a|aa|aaa)+\1$/.match("a" * 40 + "!"); "matched"; ' \
                          "rescue RegexpError => e; e.message; end")

    assert_includes message, "(a|aa|aaa)+",
                    "a match-time engine error through Regexp#match must name the pattern source"
    refute_includes message, "aaaaaaaa",
                    "a match-time engine error through Regexp#match must not embed the subject"
  end

  # The gem provides RegexpError as a StandardError subclass, so guest code
  # can rescue a bad pattern with a bare rescue or rescue StandardError.
  # @behavior RX-081
  def test_regexp_error_is_a_standard_error
    assert_equal true, eval_regexp("RegexpError.ancestors.include?(StandardError)"),
                 "RegexpError is a StandardError subclass guest code can rescue"
  end
end
