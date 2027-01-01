# frozen_string_literal: true

require "test_helper"

# E2E — how a script's URI resolves and routes references, through the
# default Guest Binary. Each expected value is what CRuby 3.4.7's uri answers
# for the same script.
class TestE2EUriResolve < Minitest::Test
  # RFC 3986 section 5.4's base and references.
  MERGE = <<~RUBY
    base = URI("http://a/b/c/d;p?q")
    resolved = %w[g:h g ./g g/ /g //g ?y g?y #s g;x . ./ .. ../ ../g ../.. ../../g ../../../g /./g /../g g. .g
                  ./../g ./g/. g/./h g/../h].map { |rel| base.merge(rel).to_s }
    resolved + [URI.join("http://a/b/", "c", "../d", "e?f").to_s, (URI("http://a/b") + "c").to_s,
                begin; URI("g").merge("h"); rescue URI::BadURIError => e; e.message; end]
  RUBY

  MERGE_ANSWERS = ["g:h", "http://a/b/c/g", "http://a/b/c/g", "http://a/b/c/g/", "http://a/g", "http://g",
                   "http://a/b/c/d;p?y", "http://a/b/c/g?y", "http://a/b/c/d;p?q#s", "http://a/b/c/g;x", "http://a/b/c/",
                   "http://a/b/c/", "http://a/b/", "http://a/b/", "http://a/b/g", "http://a/", "http://a/g", "http://a/g",
                   "http://a/g", "http://a/g", "http://a/b/c/g.", "http://a/b/c/.g", "http://a/b/g", "http://a/b/c/g/",
                   "http://a/b/c/g/h", "http://a/b/c/h", "http://a/e?f", "http://a/c", "both URI are relative"].freeze

  # @behavior UR-003
  def test_a_script_resolves_a_reference_against_a_base_uri
    assert_equal MERGE_ANSWERS, Kobako::Sandbox.new.eval(MERGE).value,
                 "URI#merge must resolve each RFC 3986 reference example as CRuby's uri does, URI.join must merge " \
                 "each in turn, and two relative URIs must raise URI::BadURIError"
  end

  ROUTE = <<~RUBY
    [["http://a/b/c/d", "http://a/b/e"], ["http://a/b/c/d", "http://a/b/c/d"], ["http://a/b/c/d?x", "http://a/b/c/d?y"],
     ["http://a/b/c", "http://b/b/c"], ["http://a/x", "https://a/x"], ["http://a/b/c/", "http://a/b/c/?q"]]
      .map { |from, to| [URI(to).route_from(from).to_s, URI(from).route_to(to).to_s, (URI(to) - from).to_s] }
  RUBY

  ROUTE_ANSWERS = [["../e"] * 3, [""] * 3, ["?y"] * 3, ["//b/b/c"] * 3, ["https://a/x"] * 3, ["?q"] * 3].freeze

  # @behavior UR-004
  def test_a_script_routes_one_uri_to_another
    assert_equal ROUTE_ANSWERS, Kobako::Sandbox.new.eval(ROUTE).value,
                 "route_from, route_to, and - must answer the relative reference CRuby's uri does between URIs " \
                 "differing in path, query, host, and scheme"
  end
end
