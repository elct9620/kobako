# frozen_string_literal: true

require "test_helper"

# E2E — a Net::HTTP response that never comes, or whose body fails before its
# end and is read again by a script that rescued the failure, through the real
# Guest Binary against peers the test holds.
class TestE2ENetworkHttpResponseFailure < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  # Reads the body into a dest, again in the block, and once the request is
  # over, answering what each raised and what arrived.
  READS_AGAIN = <<~RUBY
    raised = lambda do |&call|
      call.call
      :whole
    rescue Timeout::Error, IOError => e
      e.class.to_s
    end
    http = Net::HTTP.new("127.0.0.1", %<port>d)
    http.read_timeout = %<limit>s
    dest = +""
    response = nil
    reads = []
    reads << raised.call do
      http.request_get("/") do |answer|
        response = answer
        reads << raised.call { answer.read_body(dest) }
        reads << raised.call { answer.body }
      end
    end
    after = begin
      response&.body
    rescue IOError => e
      e.message
    end
    [reads, dest, after, response.inspect]
  RUBY

  OUT_OF_BLOCK = "attempt to read body out of block"

  def read_again(serve, limit: 60)
    with_peers(serve) do |port, mock|
      http_sandbox(port, network: mock).eval(format(READS_AGAIN, port:, limit:)).value
    end
  end

  # The limit bounds the head as it bounds the body, so one that ran out
  # before the response began witnesses nothing, and a longer one is tried.
  def read_stalled(serve)
    [0.05, 1, 20].lazy.map { |limit| read_again(serve, limit:) }.find { |answer| answer.last != "nil" }
  end

  # @behavior NW-304
  def test_a_response_cut_inside_a_chunk_raises_at_each_read
    cut = ->(peer) { answer_once(peer, "HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n5\r\nhello\r\n") }

    assert_equal [["EOFError"] * 3, "hello", OUT_OF_BLOCK, "#<Net::HTTPOK 200 OK readbody=false>"], read_again(cut),
                 "read_body(dest), body, and the Net::HTTP#request_get around them must each raise EOFError for a " \
                 "response its server closed inside a chunk, leaving what arrived in dest, and body after the " \
                 "request must raise IOError, as CRuby's do"
  end

  # @behavior NW-304
  def test_a_response_that_stalls_raises_at_each_read
    stall = lambda do |peer|
      read_head(peer)
      peer.write("HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nhe")
      # Answers once the guest lets the connection go.
      peer.read
    end

    assert_equal [["Net::ReadTimeout"] * 3, "he", OUT_OF_BLOCK, "#<Net::HTTPOK 200 OK readbody=false>"],
                 read_stalled(stall),
                 "read_body(dest), body, and the Net::HTTP#request_get around them must each raise Net::ReadTimeout " \
                 "for a response that stalls inside its body, leaving what arrived in dest, and body after the " \
                 "request must raise IOError, as CRuby's do"
  end

  GET = 'begin; Net::HTTP.get("127.0.0.1", "/", %<port>d); rescue EOFError => e; e.class.to_s; end'

  # @behavior NW-109
  def test_a_request_a_server_closes_unanswered_is_sent_once
    requests = Queue.new
    close_unanswered = ->(peer) { (requests << peer.gets) && peer.close }
    raised = with_peers(close_unanswered, count: 2) do |port, mock|
      http_sandbox(port, network: mock).eval(format(GET, port:)).value
    end

    assert_equal ["EOFError", 1], [raised, requests.size],
                 "Net::HTTP.get from a server that closes unanswered must raise EOFError after one request, never " \
                 "sending it again"
  end
end
