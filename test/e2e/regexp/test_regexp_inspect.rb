# frozen_string_literal: true

require "test_helper"

# Regexp#inspect rendering contract. The source is
# rendered as a regexp literal: / is escaped to \/, a non-whitespace control
# character becomes \xHH, and printable characters, multibyte UTF-8, and the
# whitespace controls pass through literally — matching MRI.
class TestRegexpInspect < Minitest::Test
  include RegexpGuestHelper

  # @behavior RX-060
  def test_renders_source_and_flags
    assert_equal "/a.b/i", eval_regexp("/a.b/i.inspect"),
                 "a literal /a.b/i through Regexp#inspect must render as /source/flags"
  end

  # @behavior RX-061
  def test_escapes_slash_in_source
    assert_equal "/a\\/b/", eval_regexp('Regexp.new("a/b").inspect'),
                 "a source containing / through Regexp#inspect must escape it to \\/"
  end

  # @behavior RX-061
  def test_escapes_a_slash_once_in_every_rendering
    code = 're = Regexp.new("a\\\\/b/c"); [re.source, re.inspect, re.to_s, Regexp.new(re.to_s).match?("a/b/c")]'

    assert_equal ["a\\/b/c", "/a\\/b\\/c/", "(?-mix:a\\/b\\/c)", true], eval_regexp(code),
                 "a source holding an escaped and a bare / must render each escaped once through " \
                 "Regexp#inspect and #to_s, and the string form must still match them (MRI)"
  end

  # @behavior RX-062
  def test_keeps_whitespace_controls_literal
    assert_equal "/a\nb/", eval_regexp('Regexp.new("a\nb").inspect'),
                 "a newline in the source through Regexp#inspect must stay literal (MRI)"
  end

  # @behavior RX-184
  def test_keeps_every_whitespace_control_literal
    assert_equal "/a\tb\vc\fd\re\nf/", eval_regexp('Regexp.new("a\tb\vc\fd\re\nf").inspect'),
                 "tab, vertical tab, form feed, carriage return and newline through " \
                 "Regexp#inspect must each stay literal (MRI)"
  end

  # @behavior RX-063
  def test_escapes_other_control_characters_as_hex
    assert_equal "/a\\x1Bb/", eval_regexp('Regexp.new("a\x1bb").inspect'),
                 "an ESC control byte in the source through Regexp#inspect must render as uppercase-hex \\x1B"
  end

  # @behavior RX-064
  def test_preserves_multibyte_utf8
    assert_equal "/café/", eval_regexp('Regexp.new("café").inspect'),
                 "multibyte UTF-8 in the source through Regexp#inspect must pass through unescaped"
  end
end
