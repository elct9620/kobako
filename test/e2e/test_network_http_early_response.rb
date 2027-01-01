# frozen_string_literal: true

require "test_helper"

# E2E — a script's Net::HTTP whose server answers before it read the request's
# body, through the real Guest Binary.
class TestE2ENetworkHttpEarlyResponse < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  LONG_POST = <<~RUBY
    http = Net::HTTP.new("127.0.0.1", %<port>d)
    http.write_timeout = 10
    begin
      response = http.post("/", "x" * 1_000_000)
      [response.code, response.body.size]
    rescue Timeout::Error => e
      e.class.to_s
    end
  RUBY

  # Past what the host holds of a response no script reads.
  LONG_ANSWER = 500_000

  # @behavior NW-296
  def test_a_body_is_sent_whole_past_a_response_that_ended_first
    answer, body_size, ended = post_to(lambda { |peer, body|
      write_response(peer, 10)
      body << peer.read
    })

    assert_equal [["200", 10], 1_000_000, true], [answer, body_size, ended],
                 "Net::HTTP#post must send a megabyte body whole, its last chunk included, to a server that " \
                 "answers 10 bytes before it reads any of it, and answer that response"
  end

  # @behavior NW-296
  def test_a_body_is_sent_whole_beside_a_response_the_script_has_not_read
    answer, body_size, ended = post_to(lambda { |peer, body|
      writer = Thread.new { write_response(peer, LONG_ANSWER) }
      body << peer.read
      writer.join
    })

    assert_equal [["200", LONG_ANSWER], 1_000_000, true], [answer, body_size, ended],
                 "Net::HTTP#post must go on sending a megabyte body while a 500,000-byte response to it waits " \
                 "unread, then answer that response whole, as CRuby's does"
  end

  # The script's read finds the server's end while most of the body waits on
  # kobako's side, as the server reads none of it before.
  # @behavior NW-300
  def test_a_body_is_sent_whole_to_a_server_that_closed_its_own_side
    [10, LONG_ANSWER].each do |size|
      answer, body_size, ended = post_to(lambda { |peer, body|
        write_response(peer, size)
        peer.close_write
        body << peer.read
      })

      assert_equal [["200", size], 1_000_000, true], [answer, body_size, ended],
                   "Net::HTTP#post must send a megabyte body whole to a server that answers #{size} bytes, " \
                   "closes its own side, and reads on, and answer that response, as CRuby's does"
    end
  end

  private

  def write_response(peer, size)
    peer.write("HTTP/1.1 200 OK\r\ncontent-length: #{size}\r\n\r\n#{"y" * size}")
  end

  # What a script posting a megabyte answers, how much of it reached the
  # server +serve+ plays once it read the request's head, and whether its end
  # did. The server's receive buffer holds a part of the body alone, yet more
  # than one segment, which Linux's loopback makes 64 KiB and would otherwise
  # send a piece of at each timer.
  def post_to(serve)
    body = Queue.new
    answer = with_peers(lambda { |peer|
      peer.setsockopt(:SOCKET, :RCVBUF, 128 * 1024)
      read_head(peer)
      serve.call(peer, body)
    }) do |port, mock|
      http_sandbox(port, timeout: 30, network: mock).eval(format(LONG_POST, port:)).value
    end
    content = body.pop(timeout: 20).to_s
    [answer, content.count("x"), content.end_with?("\r\n0\r\n\r\n")]
  end
end
