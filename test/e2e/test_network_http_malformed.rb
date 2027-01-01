# frozen_string_literal: true

require "test_helper"

# E2E — responses whose head or chunks bend or break HTTP's syntax, read by a
# script's Net::HTTP through the real Guest Binary against peers the test
# holds. Each expected value is what CRuby 3.4's net/http answers for the same
# bytes, except where a test says it differs.
class TestE2ENetworkHttpMalformed < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  BAD_RESPONSE = "Net::HTTPBadResponse"

  # What the script answers for +response+: the x-a header and the body, or
  # the class of what it raised.
  def read(response, script = READ)
    with_answering_peers(response) do |port, mock|
      http_sandbox(port, network: mock).eval(format(script, port:)).value
    end
  end

  def read_with(*lines, body: "hi")
    read("HTTP/1.1 200 OK\r\n#{lines.join("\r\n")}\r\n\r\n#{body}")
  end

  READ = <<~RUBY
    begin
      response = Net::HTTP.get_response("127.0.0.1", "/", %<port>d)
      [response["x-a"], response.body]
    rescue StandardError => e
      e.class.to_s
    end
  RUBY

  TWICE = <<~RUBY
    reads = []
    begin
      Net::HTTP.new("127.0.0.1", %<port>d).request_get("/") do |response|
        2.times { reads << begin; response.body; rescue StandardError => e; e.class.to_s; end }
      end
    rescue StandardError => e
      reads << e.class.to_s
    end
    reads
  RUBY

  CHUNKED_HEAD = "HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n"

  # @behavior NW-330
  def test_a_body_that_breaks_its_chunk_framing_is_a_bad_response
    assert_equal [BAD_RESPONSE] * 3, read("#{CHUNKED_HEAD}zz\r\nabc\r\n0\r\n\r\n", TWICE),
                 "Net::HTTPResponse#body, read twice, and the request around it must each raise " \
                 "Net::HTTPBadResponse for a chunk size that is no number, never the EOFError of a body cut short"
  end

  # @behavior NW-331
  def test_a_folded_header_and_a_space_before_the_colon_are_read
    assert_equal ["a b c", "hi"], read_with("x-a : a\r\n\tb\r\n   c", "content-length : 2", body: "hi!"),
                 "Net::HTTP must read a header folded over lines as one space for each fold, and a name without " \
                 "the space before its colon, as CRuby does, and a length so written must bound the body"
  end

  # @behavior NW-332
  def test_a_length_inside_a_fold_bounds_nothing
    assert_equal ["a content-length: 1", "hi"], read_with("x-a: a\r\n content-length: 1", "content-length: 2"),
                 "a content-length on a folded line must be text of the header it continues, and leave the body " \
                 "to the real one"
  end

  # @behavior NW-332
  def test_two_lengths_that_differ_are_refused_though_one_is_spaced
    assert_equal BAD_RESPONSE, read_with("content-length : 2", "content-length: 3", body: "hi!"),
                 "Net::HTTP must raise Net::HTTPBadResponse for two lengths that differ, one with a space before " \
                 "its colon, rather than frame the body by either"
  end

  # @behavior NW-333
  def test_a_response_cruby_reads_otherwise_raises
    responses = ["HTTP/1.1 200 OK\r\nx-a: b\r\n", "#{CHUNKED_HEAD}3\r\nabc\r\n0\r\nno header\r\n\r\n",
                 "HTTP/1.1 200 OK\r\ncontent-length: abc\r\n\r\nhi"]

    assert_equal ["EOFError", BAD_RESPONSE, BAD_RESPONSE], responses.map { |response| read(response) },
                 "Net::HTTP must raise EOFError for a head cut short, and Net::HTTPBadResponse for a trailer " \
                 "that is no header and for a content-length that is no number"
  end
end
