# frozen_string_literal: true

require "test_helper"

# E2E — how a script's Net::HTTP sends each request through `request`, as
# CRuby's net/http does, through the real Guest Binary against a loopback
# server. Each expected value is what CRuby 3.4's net/http answers for the
# same script.
class TestE2ENetworkHttpRequest < Minitest::Test
  include E2eGuestHelper
  include NetworkLoopback

  # A loopback HTTP server answering every request with 200 and "ok", or no
  # body to a HEAD; it hands back each request's line, body, and headers.
  def with_recording_server
    server = TCPServer.new("127.0.0.1", 0)
    seen = Queue.new
    thread = Thread.new { loop { record_request(server.accept, seen) } }
    yield server.addr[1], seen
  ensure
    thread&.kill
    server&.close
  end

  def record_request(client, seen)
    line, *headers = read_head(client)
    return client.close unless line

    seen << [line, read_content(client, headers), headers]
    body = line.start_with?("HEAD") ? "" : "ok"
    client.write("HTTP/1.1 200 OK\r\ncontent-length: #{body.bytesize}\r\n\r\n#{body}")
    client.close
  end

  # The body +headers+ announce a length for, or nil.
  def read_content(client, headers)
    length = headers.find { |h| h.downcase.start_with?("content-length:") }.to_s.split(":").last.to_i
    client.read(length) if length.positive?
  end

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
    with_recording_server do |port, _seen|
      value = http_sandbox(port).eval(format(FUNNEL, port: port)).value
      outside = %w[GET GET HEAD POST PUT PATCH DELETE OPTIONS].flat_map { |verb| [[verb, false], :start, [verb, true]] }

      assert_equal outside + [:start, :request_get, ["GET", true], :start, ["GET", true]], value,
                   "a module prepended to Net::HTTP must see each verb and Net::HTTP.get reach request, one " \
                   "outside a session twice through start, as CRuby's net/http calls them"
    end
  end

  HELPERS = <<~RUBY
    http = Net::HTTP.new("127.0.0.1", %<port>d)
    got = http.request_get("/g") { |res| res.class.to_s }
    [[got.class.to_s, got.body], http.request_head("/h").body,
     http.request_post("/p", "pp").body, http.request_put("/u", "uu").body]
  RUBY

  # @behavior NW-260
  def test_the_request_helpers_send_through_request
    with_recording_server do |port, seen|
      value = http_sandbox(port).eval(format(HELPERS, port: port)).value
      requests = Array.new(4) { seen.pop.first(2) }

      assert_equal [[["Net::HTTPOK", "ok"], nil, "ok", "ok"],
                    [["GET /g HTTP/1.1", nil], ["HEAD /h HTTP/1.1", nil], ["POST /p HTTP/1.1", "pp"],
                     ["PUT /u HTTP/1.1", "uu"]]],
                   [value, requests],
                   "Net::HTTP#request_get, #request_head, #request_post, and #request_put must send their method, " \
                   "path, and data and answer the response, as CRuby's do"
    end
  end
end
