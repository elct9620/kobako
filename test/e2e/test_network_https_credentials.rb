# frozen_string_literal: true

require "test_helper"

# E2E — a script's HTTPS ending at a peer the test holds, through a Mock
# trusting the test's own CA: the peer reads what the host sent once TLS
# ended, so a credential's headers and TLS coming first are seen on the wire.
class TestE2ENetworkHttpsCredentials < Minitest::Test
  include E2eGuestHelper
  include HttpsHeaders

  # The headers the peer read from the script's HTTPS request of +path+ with
  # +headers+, through an entry the block adds a credential to.
  def headers_sent(path, headers, &credential)
    sent_through(path, headers) { |mock| credential_sandbox(mock, &credential) }
  end

  # A Sandbox through +mock+ reaching SERVER_NAME at 443 on paths under
  # `/api/`, its entry given a credential by +credential+.
  def credential_sandbox(mock, &credential)
    mock_sandbox(mock) do |net|
      net.endpoint(SERVER_NAME, port: 443) { |rules| rules.allow(:any, "/api/*") }
      credential.call(net)
    end
  end

  def bearer(net) = net.credential(:bearer, placeholder: "kobako-token") { "s3cret" }

  # @behavior NW-050
  def test_a_credential_reaches_its_host_over_https_on_an_allowed_path
    code, headers = headers_sent("/api/repos", { "Authorization" => "Bearer kobako-token" }) { |net| bearer(net) }

    assert_equal ["200", "Bearer s3cret"], [code, headers["authorization"]],
                 "an HTTPS request to the exact host a bearer credential binds, on a path its endpoint allows, " \
                 "must reach the server with the credential's value in place of its placeholder"
  end

  # A Sandbox through +mock+ whose one entry binds a bearer credential to
  # SERVER_NAME at private addresses, and whose other leads it to public ones.
  def private_credential_sandbox(mock)
    sandbox = mock_sandbox(mock) do |net|
      net.endpoint(SERVER_NAME, port: 443, addresses: [:private])
      bearer(net)
    end
    sandbox.egress(:open) { |net| net.endpoint SERVER_NAME, port: 443 }
  end

  # @behavior NW-325
  def test_a_credential_goes_only_where_its_own_endpoint_leads
    codes = [{ "Authorization" => "Bearer kobako-token" }, {}].map do |headers|
      sent_through("/", headers) { |mock| private_credential_sandbox(mock) }.first
    end

    assert_equal ["Errno::EACCES", "200"], codes,
                 "an HTTPS request carrying a credential's placeholder must be refused where its host resolves " \
                 "to a public address only another entry opens, and pass there without the placeholder"
  end

  # A TLS peer answering one request with +fields+ as its response's headers.
  def with_tls_peer_answering(fields)
    ca, cert, key = issued_by_a_ca
    mock = Kobako::Network::Mock.new(trusted_ca: ca.to_pem)
    mock.resolve(SERVER_NAME, to: TLS_ADDRESS)
    serve = lambda do |peer|
      tls = OpenSSL::SSL::SSLSocket.new(peer, tls_context(cert, key)).tap(&:accept)
      answer_once(tls, "HTTP/1.1 200 OK\r\n#{fields.join("\r\n")}\r\ncontent-length: 0\r\n\r\n")
    end
    with_peers(serve, at: [TLS_ADDRESS, 443], mock:) { yield mock }
  end

  ECHO_SCRIPT = <<~RUBY
    Net::HTTP.start(%<name>p, 443, use_ssl: true) do |http|
      response = http.get("/api/", { "Authorization" => "Bearer kobako-token" })
      %%w[x-plain x-spaced x-folded x-own].map { |name| response[name] }
    end
  RUBY

  # @behavior NW-332
  def test_a_folded_or_spaced_header_echoing_a_credential_never_reaches_the_guest
    fields = ["x-plain: Bearer s3cret", "x-spaced : Bearer s3cret", "x-folded: seen\r\n Bearer\r\n s3cret", "x-own : b"]
    values = with_tls_peer_answering(fields) do |mock|
      credential_sandbox(mock) { |net| bearer(net) }.eval(format(ECHO_SCRIPT, name: SERVER_NAME)).value
    end

    assert_equal [nil, nil, nil, "b"], values,
                 "a response header holding the value a credential set must be kept from the script though it is " \
                 "folded or has a space before its colon, and any other spaced header must reach it"
  end

  # @behavior NW-051
  def test_a_credentials_header_leaves_every_other_header_as_the_script_set_it
    script_headers = { "Authorization" => "Bearer kobako-token", "X-Echo" => "kobako-token" }
    _, headers = headers_sent("/api/repos", script_headers) { |net| bearer(net) }

    assert_equal ["Bearer s3cret", "kobako-token"], [headers["authorization"], headers["x-echo"]],
                 "a bearer credential must set the authorization header only, " \
                 "every other header reaching the server as the script set it"
  end

  # @behavior NW-076
  def test_a_basic_pair_carrying_the_placeholder_reaches_the_server_with_the_secret
    basic = ->(password) { "Basic #{["user:#{password}"].pack("m0")}" }
    _, headers = headers_sent("/api/repos", { "Authorization" => basic.call("kobako-token") }) do |net|
      net.credential("authorization", placeholder: "kobako-token") { "s3cret" }
    end

    assert_equal basic.call("s3cret"), headers["authorization"],
                 "a credential bound to the authorization header must reach the server with a Basic pair " \
                 "encoding its placeholder decoded, the value put in its place, and encoded again"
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
    first = Queue.new
    mock = mock_resolving({ SERVER_NAME => TLS_ADDRESS })
    error = with_peers(->(peer) { answer_in_clear(peer, first) }, at: [TLS_ADDRESS, 443], mock:) do
      mock_sandbox(mock) { |net| net.endpoint SERVER_NAME, port: 443 }.eval(format(CLEAR, name: SERVER_NAME)).value
    end

    assert_equal ["\x16".b, "OpenSSL::SSL::SSLError"], [first.pop(timeout: 0), error],
                 "an HTTPS request to a server speaking only clear text must send a TLS handshake record first, " \
                 "and Net::HTTP must raise OpenSSL::SSL::SSLError rather than send the request in clear"
  end

  # Hand the first byte +peer+ reads to +first+, answer in clear, and close
  # once the client has.
  def answer_in_clear(peer, first)
    first << peer.readpartial(4096)[0]
    peer.write("HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n")
    peer.read
    peer.close
  end
end
