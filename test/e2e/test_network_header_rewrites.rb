# frozen_string_literal: true

require "test_helper"

# E2E — what a header rewrite lets a script's Net::HTTP send, through the real
# Guest Binary against a peer the test holds.
class TestE2ENetworkHeaderRewrites < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  REWRITE_SCRIPT = <<~RUBY
    begin
      Net::HTTP.start("127.0.0.1", %<port>d) do |http|
        http.get("/", { "X-Set" => "guest", "X-Drop" => "gone", "X-Keep" => "kept" })
      end.code
    rescue Errno::EACCES
      :refused
    end
  RUBY

  # The header lines the peer read, or +:refused+, for a GET through an entry
  # whose header rewrite the block answers, beside the Requests it was handed.
  def rewrite_headers(&rewrite)
    args = []
    with_http_peer do |port, requests, mock|
      value = mock_sandbox(mock) do |net|
        net.endpoint("127.0.0.1", port:)
        net.headers { |request| (args << request) && rewrite.call }
      end.eval(format(REWRITE_SCRIPT, port:)).value
      [value == :refused ? value : x_headers(requests.pop.first), args.map(&:class)]
    end
  end

  # The `x-` header lines of a request's +head+, lowercase.
  def x_headers(head) = head.drop(1).map(&:downcase).grep(/\Ax-/)

  # @behavior NW-280
  def test_a_header_rewrite_sets_and_removes_a_requests_headers
    lines, arg_classes = rewrite_headers { { "x-set" => "host", "x-drop" => nil } }

    assert_equal [["x-set: host", "x-keep: kept"], [Kobako::Egress::Request]], [lines.sort.reverse, arg_classes],
                 "a headers block answering a Hash must set x-set in place of the script's value and remove " \
                 "x-drop, every other header reaching the server as sent, and be handed a Kobako::Egress::Request"
  end

  # @behavior NW-280
  def test_a_header_rewrite_that_raises_refuses_the_request
    assert_equal :refused, rewrite_headers { raise KeyError, "no tenant" }.first,
                 "a headers block raising a StandardError must refuse the request, which raises Errno::EACCES"
  end
end
