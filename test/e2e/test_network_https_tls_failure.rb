# frozen_string_literal: true

require "test_helper"

# E2E — a script reading an HTTPS response whose TLS fails before the response
# ended, from a loopback server a Mock trusts, through the real Guest Binary.
class TestE2ENetworkHttpsTlsFailure < Minitest::Test
  include E2eGuestHelper
  include NetworkSandboxes
  include TlsLoopback

  PUBLIC = "93.184.216.34"

  REQUEST = <<~RUBY.freeze
    begin
      Net::HTTP.start("#{TlsLoopback::SERVER_NAME}", 443, use_ssl: true) { |http| http.get("/").body }
    rescue StandardError => e
      e.class.to_s
    end
  RUBY

  OK = "HTTP/1.1 200 OK\r\n"

  # Each response a server leaves unfinished, by what bounds its body.
  RESPONSES = {
    "no head" => "",
    "a content-length" => "#{OK}content-length: 9\r\n\r\nhello",
    "chunks" => "#{OK}transfer-encoding: chunked\r\n\r\n5\r\nhello\r\n",
    "the server's close" => "#{OK}\r\nhello"
  }.freeze

  # A TLS 1.3 record no key of the session sealed.
  FORGED_RECORD = "\x17\x03\x03\x00\x20".b + ("Z" * 32)

  # What the script answers for each of RESPONSES, whose server then ends as
  # the block does with its TCP socket.
  def answers_ended_by(&ending)
    ca, cert, key = issued_by_a_ca
    RESPONSES.transform_values do |response|
      serve = ->(server) { send_then_end(server, response, ending) }
      with_tls_server(cert, key, serve:) do |port|
        mock = Kobako::Network::Mock.new(trusted_ca: ca.to_pem)
        mock.resolve(SERVER_NAME, to: PUBLIC)
        mock.route(PUBLIC, 443, to: ["127.0.0.1", port])
        mock_sandbox(mock) { |net| net.endpoint SERVER_NAME, port: 443 }.eval(REQUEST).value
      end
    end
  end

  def send_then_end(server, response, ending)
    client = server.accept
    client.gets("\r\n\r\n")
    client.write(response) unless response.empty?
    ending.call(client.to_io)
  rescue IOError, SystemCallError, OpenSSL::SSL::SSLError
    nil
  end

  def assert_raises_ssl_error(answers, server_end)
    assert_equal RESPONSES.transform_values { "OpenSSL::SSL::SSLError" }, answers,
                 "Net::HTTP must raise OpenSSL::SSL::SSLError for a response whose server #{server_end}, " \
                 "whatever bounds the body, rather than answering what arrived"
  end

  # The server reads until its client closes, so its own close discards no
  # record the client has yet to read.
  # @behavior NW-301
  def test_a_record_that_fails_its_check_raises_ssl_error
    answers = answers_ended_by do |tcp|
      tcp.write(FORGED_RECORD)
      tcp.read
      tcp.close
    end

    assert_raises_ssl_error(answers, "sent a record that fails its check")
  end

  # @behavior NW-301
  def test_a_close_without_an_alert_raises_ssl_error
    assert_raises_ssl_error(answers_ended_by(&:close), "closed with no closure alert")
  end
end
