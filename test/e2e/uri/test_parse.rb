# frozen_string_literal: true

require "test_helper"

# E2E — what a script's URI parses, refuses, and leaves out, through the
# default Guest Binary. Each expected value is what CRuby 3.4.7's uri answers
# for the same script.
class TestE2EUriParse < Minitest::Test
  PARSE = <<~RUBY
    ["http://user:pa%20ss@Example.COM:8080/a/b?q=1#frag", "https://example.com", "//host/path", "rel/path?x#y",
     "ws://h/chat?x", "file:///etc/hosts", "urn:isbn:0451450523"].map do |text|
      uri = URI.parse(text)
      [uri.class.to_s, uri.scheme, uri.userinfo, uri.host, uri.port, uri.path, uri.query, uri.opaque, uri.fragment,
       uri.to_s]
    end
  RUBY

  PARSE_ANSWERS = [
    ["URI::HTTP", "http", "user:pa%20ss", "Example.COM", 8080, "/a/b", "q=1", nil, "frag",
     "http://user:pa%20ss@Example.COM:8080/a/b?q=1#frag"],
    ["URI::HTTPS", "https", nil, "example.com", 443, "", nil, nil, nil, "https://example.com"],
    ["URI::Generic", nil, nil, "host", nil, "/path", nil, nil, nil, "//host/path"],
    ["URI::Generic", nil, nil, nil, nil, "rel/path", "x", nil, "y", "rel/path?x#y"],
    ["URI::WS", "ws", nil, "h", 80, "/chat", "x", nil, nil, "ws://h/chat?x"],
    ["URI::File", "file", nil, "", nil, "/etc/hosts", nil, nil, nil, "file:///etc/hosts"],
    ["URI::Generic", "urn", nil, nil, nil, nil, nil, "isbn:0451450523", nil, "urn:isbn:0451450523"]
  ].freeze

  # @behavior UR-001
  def test_a_script_parses_a_uri_into_crubys_components
    assert_equal PARSE_ANSWERS, Kobako::Sandbox.new.eval(PARSE).value,
                 "URI.parse must answer the class, components, default port, and string CRuby's uri does for " \
                 "each scheme and each kind of reference"
  end

  # @behavior UR-015
  def test_a_script_reference_with_an_empty_authority_part_keeps_none
    script = '[URI("///x").host, URI("///x").to_s, URI.join("http://a/b", "///x").to_s, URI("file:///x").host, ' \
             'URI("http://@a/").userinfo, URI("http://@a/").to_s, URI("http://:@a/").userinfo]'
    assert_equal [nil, "/x", "http://a/x", "", nil, "http://a/", ":"], Kobako::Sandbox.new.eval(script).value,
                 "URI.parse must read an empty host in a relative reference, and an empty userinfo, as none, as " \
                 "CRuby's uri does"
  end

  INVALID = <<~'RUBY'
    ["http://a/ b", "http://a:b/", "1a:b", "http://a/#x#y", "http://a/\xC3\xA9", 1].map do |text|
      begin
        URI.parse(text).to_s
      rescue URI::InvalidURIError => e
        e.class.to_s
      end
    end
  RUBY

  # @behavior UR-002
  def test_a_script_text_that_is_not_a_uri_raises_invalid_uri_error
    assert_equal ["URI::InvalidURIError"] * 6, Kobako::Sandbox.new.eval(INVALID).value,
                 "URI.parse must raise URI::InvalidURIError for a space, a bad port, a bad scheme, two " \
                 "fragments, a non-ASCII byte, and an Integer, as CRuby's uri does"
  end

  KERNEL = <<~RUBY
    uri = URI("http://x/")
    [URI(uri).equal?(uri), URI("http://y/").to_s, begin; URI(3); rescue ArgumentError => e; e.message; end,
     URI::DEFAULT_PARSER.equal?(URI::RFC3986_PARSER), URI::DEFAULT_PARSER.split("http://a/b?c"),
     URI::InvalidURIError.superclass.to_s, URI::Error.superclass.to_s]
  RUBY

  # @behavior UR-013
  def test_a_script_uri_call_takes_a_uri_or_a_string
    assert_equal [true, "http://y/", "bad argument (expected URI object or URI string)", true,
                  ["http", nil, "a", nil, nil, "/b", nil, "c", nil], "URI::Error", "StandardError"],
                 Kobako::Sandbox.new.eval(KERNEL).value,
                 "URI() must answer a URI as itself and parse a String, refusing anything else, and the default " \
                 "parser must split as CRuby's RFC 3986 parser does"
  end

  ABSENT = <<~RUBY
    [%i[FTP MailTo LDAP LDAPS RFC2396_PARSER].map { |name| URI.const_defined?(name) }, URI.respond_to?(:regexp),
     URI.respond_to?(:extract), URI("mailto:a@b").class.to_s]
  RUBY

  # @behavior UR-014
  def test_a_script_uri_leaves_out_the_schemes_no_guest_client_speaks
    assert_equal [[false] * 5, false, false, "URI::Generic"], Kobako::Sandbox.new.eval(ABSENT).value,
                 "URI must define no FTP, MailTo, or LDAP class, no RFC 2396 parser, and no regexp or extract, so " \
                 "a mailto URI parses as URI::Generic"
  end
end
