# frozen_string_literal: true

require "test_helper"

# E2E — the methods a script's Net::HTTP sends beyond GET and its kin, as
# CRuby's net/http names them, through the real Guest Binary against peers
# the test holds. Each expected value is what CRuby 3.4's net/http answers
# for the same script.
class TestE2ENetworkHttpMethods < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  GENERIC = <<~RUBY
    http = Net::HTTP.new("127.0.0.1", %<port>d)
    refusal = lambda do |&build|
      build.call
    rescue ArgumentError => e
      e.message
    end
    purge = Net::HTTPGenericRequest.new("PURGE", false, true, "/x", { "X-A" => "1" })
    shape = [purge.method, purge.path, purge.request_body_permitted?, purge.response_body_permitted?,
             purge["x-a"], purge["accept"], purge.inspect]
    permits = [Net::HTTP::Get, Net::HTTP::Head, Net::HTTP::Post].map do |kind|
      request = kind.new("/")
      [request.request_body_permitted?, request.response_body_permitted?]
    end
    messages = [refusal.call { Net::HTTPGenericRequest.new("GET", false, true, nil) },
                refusal.call { Net::HTTPGenericRequest.new("GET", false) },
                refusal.call { Net::HTTP::Get.new("/", {}, 3) }]
    bodies = [http.request(purge).body,
              http.request(Net::HTTPGenericRequest.new("HEAD", false, false, "/hd")).body,
              http.request(Net::HTTPGenericRequest.new("POST", true, true, "/pb"), "zz").body]
    [shape, permits, messages, bodies]
  RUBY

  GENERIC_ANSWERS = [
    ["PURGE", "/x", false, true, "1", "*/*", "#<Net::HTTPGenericRequest PURGE>"],
    [[false, true], [false, false], [true, true]],
    ["no HTTP request path given", "wrong number of arguments (given 2, expected 4..5)",
     "wrong number of arguments (given 3, expected 1..2)"],
    ["ok", nil, "ok"]
  ].freeze

  WEBDAV = <<~RUBY
    http = Net::HTTP.new("127.0.0.1", %<port>d)
    classes = %%w[Trace Propfind Proppatch Mkcol Copy Move Lock Unlock].map do |name|
      kind = Net::HTTP.const_get(name)
      [kind::METHOD, kind::REQUEST_HAS_BODY, kind::RESPONSE_HAS_BODY]
    end
    bodies = [http.trace("/t"), http.propfind("/pf"), http.propfind("/pf2", "<x/>", { "Depth" => "1" }),
              http.proppatch("/pp", "<p/>"), http.mkcol("/mk"), http.mkcol("/mk2", "m"),
              http.copy("/cp", { "Destination" => "/d" }), http.move("/mv"), http.lock("/l", "<l/>"),
              http.unlock("/u", "")].map(&:body)
    counts = [-> { http.trace }, -> { http.propfind }, -> { http.proppatch("/") }, -> { http.lock("/", "", {}, 1) }]
             .map do |call|
               call.call
             rescue ArgumentError => e
               e.message
             end
    [classes, bodies.uniq, counts]
  RUBY

  WEBDAV_ANSWERS = [
    [["TRACE", false, true], ["PROPFIND", true, true], ["PROPPATCH", true, true], ["MKCOL", true, true],
     ["COPY", false, true], ["MOVE", false, true], ["LOCK", true, true], ["UNLOCK", true, true]],
    ["ok"],
    ["wrong number of arguments (given 0, expected 1..2)", "wrong number of arguments (given 0, expected 1..3)",
     "wrong number of arguments (given 1, expected 2..3)", "wrong number of arguments (given 4, expected 2..3)"]
  ].freeze

  WEBDAV_REQUESTS = [
    ["TRACE /t HTTP/1.1", nil, []],
    ["PROPFIND /pf HTTP/1.1", nil, ["depth: 0", "content-type: application/x-www-form-urlencoded"]],
    ["PROPFIND /pf2 HTTP/1.1", "<x/>", ["depth: 1", "content-type: application/x-www-form-urlencoded"]],
    ["PROPPATCH /pp HTTP/1.1", "<p/>", ["content-type: application/x-www-form-urlencoded"]],
    ["MKCOL /mk HTTP/1.1", nil, ["content-type: application/x-www-form-urlencoded"]],
    ["MKCOL /mk2 HTTP/1.1", "m", ["content-type: application/x-www-form-urlencoded"]],
    ["COPY /cp HTTP/1.1", nil, ["destination: /d"]],
    ["MOVE /mv HTTP/1.1", nil, []],
    ["LOCK /l HTTP/1.1", "<l/>", ["content-type: application/x-www-form-urlencoded"]],
    ["UNLOCK /u HTTP/1.1", nil, ["content-type: application/x-www-form-urlencoded"]]
  ].freeze

  # The request line, body, and the headers a WebDAV method names, of the next
  # +count+ requests.
  def take_webdav_requests(requests, count)
    Array.new(count) do
      line, body, headers = requests.pop
      [line, body, headers.map(&:downcase).grep(/\A(depth|content-type|destination):/)]
    end
  end

  # @behavior NW-264
  def test_trace_and_the_webdav_methods_send_as_crubys
    with_recording_peers(10) do |port, requests, mock|
      value = http_sandbox(port, network: mock).eval(format(WEBDAV, port:)).value

      assert_equal [WEBDAV_ANSWERS, WEBDAV_REQUESTS], [value, take_webdav_requests(requests, 10)],
                   "Net::HTTP#trace and the WebDAV methods must send their name, body, and default Depth, and " \
                   "take the arguments CRuby's do"
    end
  end

  # @behavior NW-262
  def test_a_generic_request_names_its_own_method
    with_recording_peers(3) do |port, requests, mock|
      value = http_sandbox(port, network: mock).eval(format(GENERIC, port:)).value

      assert_equal [GENERIC_ANSWERS,
                    [["PURGE /x HTTP/1.1", nil], ["HEAD /hd HTTP/1.1", nil], ["POST /pb HTTP/1.1", "zz"]]],
                   [value, take_requests(requests, 3)],
                   "Net::HTTPGenericRequest.new(method, reqbody, resbody, path) must send its own method, " \
                   "permitting a request and a response body as it was told, as CRuby's does"
    end
  end
end
