# frozen_string_literal: true

require "test_helper"

# E2E — how a script's URI encodes and decodes forms and components,
# through the default Guest Binary. Each expected value is what CRuby
# 3.4.7's uri answers for the same script.
class TestE2EUriCodecs < Minitest::Test
  FORM = <<~RUBY
    [URI.encode_www_form([["a", "1 2"], ["b", nil], ["c", ["x", nil, "y"]], [:d, 3], ["é", "*-._~"]]),
     URI.encode_www_form("a" => "b"),
     URI.decode_www_form("a=1&b=2+3&c&=d&e=%zz&&f=%41"),
     URI.decode_www_form("a=1;b=2", separator: ";"),
     URI.decode_www_form("x&a=1", isindex: true),
     begin; URI.decode_www_form("é=1"); rescue ArgumentError => e; e.message; end]
  RUBY

  FORMS = ["a=1+2&b&c=x&&c=y&d=3&%C3%A9=*-._%7E", "a=b",
           [["a", "1"], ["b", "2 3"], ["c", ""], ["", "d"], ["e", "%zz"], ["", ""], ["f", "A"]],
           [%w[a 1], %w[b 2]], [["", "x"], ["a", "1"]],
           "the input of URI.decode_www_form must be ASCII only string"].freeze

  # @behavior UR-011
  def test_a_script_encodes_and_decodes_a_form
    assert_equal FORMS, Kobako::Sandbox.new.eval(FORM).value,
                 "encode_www_form and decode_www_form must answer CRuby's form for nil and Array values, a " \
                 "separator, and isindex, and decoding non-ASCII text must raise ArgumentError"
  end

  COMPONENT = <<~RUBY
    [URI.encode_www_form_component("a b+c/é*~"), URI.encode_uri_component("a b+c/é*~"),
     URI.decode_www_form_component("a+b%20c%2b"), URI.decode_uri_component("a+b%20c%2b"),
     URI.decode_www_form_component("%e3%81%82") == "あ",
     begin; URI.decode_www_form_component("%zz"); rescue ArgumentError => e; e.message; end]
  RUBY

  # @behavior UR-012
  def test_a_script_escapes_a_uri_component
    assert_equal ["a+b%2Bc%2F%C3%A9*%7E", "a%20b%2Bc%2F%C3%A9*%7E", "a b c+", "a+b c+", true,
                  "invalid %-encoding (%zz)"], Kobako::Sandbox.new.eval(COMPONENT).value,
                 "a form component must write a space as + and a URI component as %20, each decoding back as " \
                 "CRuby's uri does, and a bad escape must raise ArgumentError"
  end
end
