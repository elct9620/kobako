# frozen_string_literal: true

require "test_helper"

# E2E — Net::HTTP taking a URI where CRuby's net/http takes one, through the
# real Guest Binary against peers the test holds: the class helpers, a
# request built from a URI, and the URI a response answers. Each expected
# value is what CRuby 3.4.7 answers for the same script against the same kind
# of server.
class TestE2ENetworkHttpUri < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  URI_FORMS = <<~'RUBY'
    base = "http://127.0.0.1:%<port>d"
    answers = []
    answers << Net::HTTP.get(URI("#{base}/u?q=1"))
    answers << Net::HTTP.get(URI("#{base}/h"), { "X-A" => "1" })
    response = Net::HTTP.get_response(URI("#{base}/r"))
    answers << [response.code, response.uri.to_s]
    answers << Net::HTTP.post(URI("#{base}/p"), "d", { "Content-Type" => "text/plain" }).body
    answers << Net::HTTP.put(URI("#{base}/t"), "e").code
    answers << Net::HTTP.post_form(URI("http://u:pw@127.0.0.1:%<port>d/f"), { "a" => "1 2" }).code
    request = Net::HTTP::Get.new(URI("#{base}/g?x"))
    answers << [request.path, request.uri.to_s, Net::HTTP::Get.new("/p").uri]
    http = Net::HTTP.new("127.0.0.1", %<port>d)
    answers << http.request(Net::HTTP::Get.new(URI("http://127.0.0.1/z"))).uri.to_s
    answers << http.get(URI("#{base}/i")).body
    answers << Net::HTTP.get("127.0.0.1", "/old", %<port>d)
    answers << [URI("ws://h/"), URI("http:/x")].map do |uri|
      begin
        Net::HTTP::Get.new(uri)
      rescue ArgumentError => e
        e.message
      end
    end
    answers
  RUBY

  def answers(port)
    base = "http://127.0.0.1:#{port}"
    ["ok", "ok", ["200", "#{base}/r"], "ok", "200", "200", ["/g?x", "#{base}/g?x", nil], "#{base}/z", "ok", "ok",
     ["not an HTTP URI", "no host component for URI"]]
  end

  REQUESTS = [["GET /u?q=1 HTTP/1.1", nil], ["GET /h HTTP/1.1", nil], ["GET /r HTTP/1.1", nil],
              ["POST /p HTTP/1.1", "d"], ["PUT /t HTTP/1.1", "e"], ["POST /f HTTP/1.1", "a=1+2"],
              ["GET /z HTTP/1.1", nil], ["GET /i HTTP/1.1", nil], ["GET /old HTTP/1.1", nil]].freeze

  # Each request's line and body, and whether get carried the headers it was
  # given and post_form the URI's user as basic authentication.
  def take_requests_with_authorization(queue)
    requests = Array.new(REQUESTS.size) { queue.pop }
    carried = [[1, "x-a: 1"], [5, "authorization: Basic dTpwdw=="]].all? do |at, field|
      requests[at][2].any? { |header| header.casecmp?(field) }
    end
    [requests.map { |request| request.first(2) }, carried]
  end

  # @behavior NW-265
  def test_net_http_takes_a_uri_as_crubys
    with_recording_peers(9) do |port, requests, mock|
      value = http_sandbox(port, network: mock).eval(format(URI_FORMS, port:)).value

      assert_equal [answers(port), REQUESTS, true], [value, *take_requests_with_authorization(requests)],
                   "Net::HTTP.get, get_response, post, put, post_form, a request built from a URI, and a " \
                   "response's uri must send and answer what CRuby's net/http does, post_form authenticating " \
                   "as the URI's user"
    end
  end
end
