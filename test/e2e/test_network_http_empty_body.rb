# frozen_string_literal: true

require "test_helper"

# E2E — how a request without content is framed, through the real Guest Binary
# against peers the test holds. Each expected value is what CRuby 3.4's
# net/http sends for the same script.
class TestE2ENetworkHttpEmptyBody < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  REQUESTS = <<~RUBY
    http = Net::HTTP.new("127.0.0.1", %<port>d)
    [http.post("/", ""), http.put("/", ""), http.patch("/", ""), http.request(Net::HTTP::Post.new("/")),
     http.get("/"), http.delete("/")].map(&:code)
  RUBY

  # @behavior NW-312
  def test_an_empty_post_declares_a_length_of_zero
    headers = Queue.new
    with_peers(->(peer) { answer_noting_framing(peer, headers) }, count: 6) do |port, mock|
      codes = http_sandbox(port, network: mock).eval(format(REQUESTS, port:)).value

      assert_equal [["200"] * 6, ([["content-length: 0"]] * 4) + [[], []]], [codes, Array.new(6) { headers.pop }],
                   "Net::HTTP's POST, PUT, and PATCH without content must declare content-length: 0, and a GET " \
                   "and a DELETE no length, as CRuby's do"
    end
  end

  private

  # Answer +peer+'s request, handing +headers+ the headers that frame it.
  def answer_noting_framing(peer, headers)
    headers << read_head(peer).map(&:downcase).grep(/\A(?:content-length|transfer-encoding):/).map(&:strip)
    peer.write("HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n")
    peer.close
  end
end
