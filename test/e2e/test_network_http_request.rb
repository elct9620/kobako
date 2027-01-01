# frozen_string_literal: true

require "test_helper"

# E2E — how a script's Net::HTTP sends each request through `request`, as
# CRuby's net/http does, through the real Guest Binary against peers the test
# holds. Each expected value is what CRuby 3.4's net/http answers for the
# same script.
class TestE2ENetworkHttpRequest < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  FUNNEL = <<~RUBY
    $seen = []
    module Tap
      def request(req, body = nil, &block)
        $seen << [req.method, started?]
        super
      end

      def start(...)
        $seen << :start
        super
      end

      def request_get(...)
        $seen << :request_get
        super
      end
    end
    Net::HTTP.prepend(Tap)
    http = Net::HTTP.new("127.0.0.1", %<port>d)
    http.request(Net::HTTP::Get.new("/r"))
    http.get("/g"); http.head("/h"); http.post("/p", "x"); http.put("/u", "x"); http.patch("/a", "x")
    http.delete("/d"); http.options("/o")
    Net::HTTP.get("127.0.0.1", "/c", %<port>d)
    Net::HTTP.start("127.0.0.1", %<port>d) { |session| session.get("/s") }
    $seen
  RUBY

  # @behavior NW-261
  def test_a_scripts_own_request_sees_every_request
    with_recording_peers(10) do |port, _requests, mock|
      value = http_sandbox(port, network: mock).eval(format(FUNNEL, port:)).value
      outside = %w[GET GET HEAD POST PUT PATCH DELETE OPTIONS].flat_map { |name| [[name, false], :start, [name, true]] }

      assert_equal outside + [:start, :request_get, ["GET", true], :start, ["GET", true]], value,
                   "a module prepended to Net::HTTP must see each method and Net::HTTP.get reach request, one " \
                   "outside a session twice through start, as CRuby's net/http calls them"
    end
  end

  HELPERS = <<~RUBY
    http = Net::HTTP.new("127.0.0.1", %<port>d)
    got = http.request_get("/g") { |res| res.class.to_s }
    [[got.class.to_s, got.body], http.request_head("/h").body,
     http.request_post("/p", "pp").body, http.request_put("/u", "uu").body]
  RUBY

  SEND_REQUEST = <<~RUBY
    http = Net::HTTP.new("127.0.0.1", %<port>d)
    patched = http.send_request("PATCH", "/s", "ss")
    [[patched.class.to_s, patched.body], http.send_request("HEAD", "/sh").body, http.send_request("PURGE", "/q").body]
  RUBY

  # @behavior NW-263
  def test_send_request_sends_the_method_it_names
    with_recording_peers(3) do |port, requests, mock|
      value = http_sandbox(port, network: mock).eval(format(SEND_REQUEST, port:)).value

      assert_equal [[["Net::HTTPOK", "ok"], nil, "ok"],
                    [["PATCH /s HTTP/1.1", "ss"], ["HEAD /sh HTTP/1.1", nil], ["PURGE /q HTTP/1.1", nil]]],
                   [value, take_requests(requests, 3)],
                   "Net::HTTP#send_request must send the method it names with its data, reading no body for a " \
                   "HEAD, as CRuby's does"
    end
  end

  # @behavior NW-260
  def test_the_request_helpers_send_through_request
    with_recording_peers(4) do |port, requests, mock|
      value = http_sandbox(port, network: mock).eval(format(HELPERS, port:)).value

      assert_equal [[["Net::HTTPOK", "ok"], nil, "ok", "ok"],
                    [["GET /g HTTP/1.1", nil], ["HEAD /h HTTP/1.1", nil], ["POST /p HTTP/1.1", "pp"],
                     ["PUT /u HTTP/1.1", "uu"]]],
                   [value, take_requests(requests, 4)],
                   "Net::HTTP#request_get, #request_head, #request_post, and #request_put must send their method, " \
                   "path, and data and answer the response, as CRuby's do"
    end
  end
end
