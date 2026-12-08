# frozen_string_literal: true

require "test_helper"

# E2E — a script's HTTPS ending at a peer the test holds, through a Mock
# trusting the test's own CA: the peer reads what the host sent once TLS
# ended, so a credential's swap and TLS coming first are seen on the wire.
class TestE2ENetworkHttpsCredentials < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs
  include TlsLoopback

  PUBLIC = "93.184.216.34"

  # The script's HTTPS GET of +path+ to SERVER_NAME with +headers+, as the
  # status code, or the class of what it raised.
  REQUEST = <<~RUBY
    begin
      Net::HTTP.start(%<name>p, 443, use_ssl: true) { |http| http.get(%<path>p, %<headers>p).code }
    rescue StandardError => e
      e.class.to_s
    end
  RUBY

  # The headers the peer read from the script's HTTPS request of +path+ with
  # +headers+, through an entry the block adds a credential to.
  def headers_sent(path, headers, &credential)
    ca, cert, key = issued_by_a_ca
    mock = mock_resolving({ SERVER_NAME => PUBLIC }, trusted_ca: ca.to_pem)
    seen = Queue.new
    peer = serving_pair(mock) { |pair| serve_tls(pair, cert, key, seen) }
    script = format(REQUEST, name: SERVER_NAME, path: path, headers: headers)
    code = credential_sandbox(mock, &credential).eval(script).value
    [code, served(peer, seen)]
  end

  # A Sandbox through +mock+ reaching SERVER_NAME at 443 on paths under
  # `/api/`, its entry given a credential by +credential+.
  def credential_sandbox(mock, &credential)
    mock_sandbox(mock) do |net|
      net.endpoint(SERVER_NAME, port: 443) { |rules| rules.allow(:any, "/api/*") }
      credential.call(net)
    end
  end

  # A Thread serving with the block the pair +mock+ makes for PUBLIC at 443,
  # made before the script dials it.
  def serving_pair(mock)
    pair = mock.pair(PUBLIC, 443)
    Thread.new { yield pair }
  end

  # What +peer+ handed +seen+ once it finished serving.
  def served(peer, seen)
    peer.join(5) or flunk "the peer never finished serving within 5 seconds"
    seen.pop(timeout: 0)
  end

  # End TLS on +peer+ as +cert+, read one request's head into +seen+, and
  # answer it with no body.
  def serve_tls(peer, cert, key, seen)
    tls = OpenSSL::SSL::SSLSocket.new(peer, tls_context(cert, key))
    tls.accept
    seen << read_head(tls).drop(1).to_h { |line| line.split(": ", 2).then { |name, value| [name.downcase, value] } }
    tls.write("HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
    tls.close
  rescue OpenSSL::SSL::SSLError, IOError, SystemCallError
    nil
  ensure
    peer.close
  end

  def bearer(net) = net.credential(:bearer, placeholder: "kobako-token") { "s3cret" }

  # @behavior NW-050
  def test_a_credential_reaches_its_host_over_https_on_an_allowed_path
    sent = headers_sent("/api/repos", { "Authorization" => "Bearer kobako-token" }) { |net| bearer(net) }

    assert_equal ["200", "Bearer s3cret"], [sent.first, sent.last["authorization"]],
                 "an HTTPS request to the exact host a bearer credential binds, on a path its endpoint allows, " \
                 "must reach the server with the credential's value in place of its placeholder"
  end

  # @behavior NW-051
  def test_a_swap_leaves_every_other_header_as_the_script_set_it
    headers = { "Authorization" => "Bearer kobako-token", "X-Echo" => "kobako-token" }
    sent = headers_sent("/api/repos", headers) { |net| bearer(net) }.last

    assert_equal ["Bearer s3cret", "kobako-token"], [sent["authorization"], sent["x-echo"]],
                 "a bearer credential's value must replace its placeholder in the authorization header only, " \
                 "every other header reaching the server as the script set it"
  end

  # @behavior NW-076
  def test_a_basic_pair_carrying_the_placeholder_reaches_the_server_with_the_secret
    basic = ->(password) { "Basic #{["user:#{password}"].pack("m0")}" }
    sent = headers_sent("/api/repos", { "Authorization" => basic.call("kobako-token") }) do |net|
      net.credential("authorization", placeholder: "kobako-token") { "s3cret" }
    end

    assert_equal basic.call("s3cret"), sent.last["authorization"],
                 "a credential bound to the authorization header must reach the server with a Basic pair " \
                 "encoding its placeholder decoded, the value swapped in, and encoded again"
  end

  CLEAR = <<~RUBY
    begin
      Net::HTTP.start(%<name>p, 443, use_ssl: true) { |http| http.get("/") }
    rescue OpenSSL::SSL::SSLError => e
      e.class.to_s
    end
  RUBY

  # @behavior NW-048
  def test_an_https_request_sends_a_tls_record_before_any_http
    mock = mock_resolving({ SERVER_NAME => PUBLIC })
    first = Queue.new
    peer = serving_pair(mock) { |pair| answer_in_clear(pair, first) }
    raised = mock_sandbox(mock) do |net|
      net.endpoint SERVER_NAME, port: 443
    end.eval(format(CLEAR, name: SERVER_NAME)).value

    assert_equal ["\x16".b, "OpenSSL::SSL::SSLError"], [served(peer, first), raised],
                 "an HTTPS request to a server speaking only clear text must send a TLS handshake record first, " \
                 "and Net::HTTP must raise OpenSSL::SSL::SSLError rather than send the request in clear"
  end

  # Hand the first byte +peer+ reads to +first+, answer in clear, and close
  # once the client has.
  def answer_in_clear(peer, first)
    first << peer.readpartial(4096)[0]
    peer.write("HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n")
    peer.read
  rescue IOError, SystemCallError
    nil
  ensure
    peer.close
  end
end
