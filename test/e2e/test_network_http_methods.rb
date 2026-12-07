# frozen_string_literal: true

require "test_helper"

# E2E — the methods a script's Net::HTTP sends beyond GET and its kin, as
# CRuby's net/http names them, through the real Guest Binary against a
# loopback server. Each expected value is what CRuby 3.4's net/http answers
# for the same script.
class TestE2ENetworkHttpMethods < Minitest::Test
  include E2eGuestHelper
  include NetworkLoopback
  include RecordingServer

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
    refused = [refusal.call { Net::HTTPGenericRequest.new("GET", false, true, nil) },
               refusal.call { Net::HTTPGenericRequest.new("GET", false) },
               refusal.call { Net::HTTP::Get.new("/", {}, 3) }]
    bodies = [http.request(purge).body,
              http.request(Net::HTTPGenericRequest.new("HEAD", false, false, "/hd")).body,
              http.request(Net::HTTPGenericRequest.new("POST", true, true, "/pb"), "zz").body]
    [shape, permits, refused, bodies]
  RUBY

  GENERIC_ANSWERS = [
    ["PURGE", "/x", false, true, "1", "*/*", "#<Net::HTTPGenericRequest PURGE>"],
    [[false, true], [false, false], [true, true]],
    ["no HTTP request path given", "wrong number of arguments (given 2, expected 4..5)",
     "wrong number of arguments (given 3, expected 1..2)"],
    ["ok", nil, "ok"]
  ].freeze

  # @behavior NW-262
  def test_a_generic_request_names_its_own_method
    with_recording_server do |port, seen|
      value = http_sandbox(port).eval(format(GENERIC, port: port)).value

      assert_equal [GENERIC_ANSWERS,
                    [["PURGE /x HTTP/1.1", nil], ["HEAD /hd HTTP/1.1", nil], ["POST /pb HTTP/1.1", "zz"]]],
                   [value, recorded(seen, 3)],
                   "Net::HTTPGenericRequest.new(method, reqbody, resbody, path) must send its own method, " \
                   "permitting a request and a response body as it was told, as CRuby's does"
    end
  end
end
