# frozen_string_literal: true

require "test_helper"

# E2E — how a script's URI sets, compares, and builds its components, and
# what each scheme class adds, through the default Guest Binary. Each
# expected value is what CRuby 3.4.7's uri answers for the same script.
class TestE2EUriComponents < Minitest::Test
  SETTERS = <<~RUBY
    uri = URI("http://a/")
    steps = []
    steps << (uri.scheme = "HTTPS"; uri.to_s)
    steps << (begin; uri.host = "b c"; rescue URI::InvalidComponentError => e; e.message; end)
    steps << (uri.host = "b.com"; uri.port = "8080"; [uri.port, uri.to_s])
    steps << (uri.userinfo = "u:p"; [uri.user, uri.password, uri.to_s])
    steps << (begin; uri.path = "rel"; rescue URI::InvalidComponentError => e; e.message; end)
    steps << (uri.query = "a b|c"; uri.query)
    steps << (uri.fragment = "x y"; uri.fragment)
    steps << (begin; uri.opaque = "x"; rescue URI::InvalidURIError => e; e.message; end)
    steps << (uri.hostname = "::1"; [uri.host, uri.hostname])
    steps << (begin; uri.set_host("x"); rescue NoMethodError; :protected; end)
  RUBY

  SET = ["https://a/", "bad component(expected host component): b c", [8080, "https://b.com:8080/"],
         ["u", "p", "https://u:p@b.com:8080/"], "bad component(expected absolute path component): rel", "a%20b|c",
         "x%20y", "cannot set opaque with host, port, userinfo or path", ["[::1]", "::1"], :protected].freeze

  # @behavior UR-005
  def test_a_script_uri_setters_check_what_they_are_given
    assert_equal SET, Kobako::Sandbox.new.eval(SETTERS).value,
                 "each URI setter must rewrite the URI or raise the error CRuby's uri does, escaping a query and " \
                 "fragment, and set_host must stay protected"
  end

  COMPARE = <<~RUBY
    uri = URI("HTTP://ExAmple.COM")
    [uri.normalize.to_s, uri == URI("http://example.com/"), URI("http://a/").eql?(URI("http://a/")),
     URI("http://a/").hash == URI("http://a/").hash, uri.inspect, URI("http://a:80/b").select(:host, :port),
     URI("http://a/").component, URI("http://a/").hierarchical?, URI("mailto:a@b").hierarchical?,
     URI("/x").relative?, URI("http://u%40x:p%3A@a/").decoded_user, URI("http://u%40x:p%3A@a/").decoded_password]
  RUBY

  COMPARE_ANSWERS = ["http://example.com/", true, true, true, "#<URI::HTTP http://ExAmple.COM>", ["a", 80],
                     %i[scheme userinfo host port path query fragment], true, false, true, "u@x", "p:"].freeze

  # @behavior UR-006
  def test_a_script_compares_and_normalizes_uris
    assert_equal COMPARE_ANSWERS, Kobako::Sandbox.new.eval(COMPARE).value,
                 "normalize, ==, eql?, hash, inspect, select, component, and the decoded userinfo must answer what " \
                 "CRuby's uri does"
  end

  BUILD = <<~RUBY
    [URI::Generic.build(["http", nil, "h", 81, nil, "/p", nil, "q", "f"]).to_s,
     URI::HTTP.build(["u", "h", 80, "/p", "q", "f"]).to_s,
     URI::HTTP.build(host: "h", path: "/x", query: "a=1").to_s,
     URI::HTTP.build2(host: "h", path: "/a b").to_s,
     begin; URI::HTTP.build(host: "h", path: "/a b"); rescue URI::InvalidComponentError => e; e.message; end,
     begin; URI::HTTP.build(3); rescue ArgumentError => e; e.message; end]
  RUBY

  BUILD_ANSWERS = [
    "http://h:81/p?q#f", "http://u@h/p?q#f", "http://h/x?a=1", "http://h/a%20b",
    "bad component(expected absolute path component): /a b",
    "expected Array of or Hash of components of URI::HTTP (userinfo, host, port, path, query, fragment)"
  ].freeze

  # @behavior UR-007
  def test_a_script_builds_a_uri_from_its_components
    assert_equal BUILD_ANSWERS, Kobako::Sandbox.new.eval(BUILD).value,
                 "Generic.build and HTTP.build must build from an Array or a Hash as CRuby's uri does, build2 " \
                 "escaping what build refuses"
  end

  HTTP = <<~RUBY
    [URI("http://a/b?c").request_uri, URI("http://a").request_uri, URI("ws://a/b?c").request_uri,
     URI("http://a:80/").authority, URI("http://a:81/").authority, URI("https://a:81/").origin,
     URI("https://a/").port, URI("wss://a/").port, URI::HTTPS.default_port]
  RUBY

  # @behavior UR-008
  def test_a_script_http_and_ws_uris_name_a_request
    assert_equal ["/b?c", "/", "/b?c", "a", "a:81", "https://a:81", 443, 443, 443],
                 Kobako::Sandbox.new.eval(HTTP).value,
                 "request_uri, authority, origin, and each secure scheme's port must answer what CRuby's uri does"
  end

  FILE = <<~RUBY
    uri = URI("file://localhost/etc/hosts")
    [uri.host, uri.path, uri.to_s, URI::File.build(host: "h", path: "/x").to_s,
     begin; uri.userinfo = "u"; rescue URI::InvalidURIError => e; e.message; end,
     (uri.port = 1; uri.port)]
  RUBY

  # @behavior UR-009
  def test_a_script_file_uri_drops_localhost_and_refuses_userinfo
    assert_equal ["", "/etc/hosts", "file:///etc/hosts", "file://h/x", "cannot set userinfo for file URI", nil],
                 Kobako::Sandbox.new.eval(FILE).value,
                 "a file URI must read localhost as the empty host, refuse userinfo, and keep no port, as CRuby's " \
                 "uri does"
  end

  SCHEMES = <<~RUBY
    class Gopher < URI::Generic
      DEFAULT_PORT = 70
    end
    URI.register_scheme("GOPHER", Gopher)
    URI.register_scheme("x.y+z-w", Gopher)
    [URI("gopher://h/x").class.to_s, URI("gopher://h/x").port, URI("x.y+z-w://h/x").class.to_s,
     URI.scheme_list.keys.sort,
     URI.for("zzz", nil, "h", nil, nil, "/", nil, nil, nil).class.to_s,
     URI.for("zzz", nil, "h", nil, nil, "/", nil, nil, nil, default: URI::HTTP).class.to_s,
     begin; URI.register_scheme("1a", Gopher); rescue NameError => e; e.class.to_s; end,
     begin; URI.for("1a"); rescue NameError => e; e.class.to_s; end,
     begin; URI.register_scheme("gö", Gopher); rescue ArgumentError => e; e.class.to_s; end]
  RUBY

  # @behavior UR-010
  def test_a_script_registers_a_scheme_of_its_own
    assert_equal ["Gopher", 70, "Gopher", %w[FILE GOPHER HTTP HTTPS WS WSS X.Y+Z-W], "URI::Generic", "URI::HTTP",
                  "NameError", "NameError", "ArgumentError"],
                 Kobako::Sandbox.new.eval(SCHEMES).value,
                 "a scheme a script registers, even one holding . + or -, must parse to its class and an unknown " \
                 "one to URI.for's default; a scheme outside ASCII must raise ArgumentError, and a name no " \
                 "constant takes NameError on registering or URI.for, as CRuby's uri 1.1 does"
  end
end
