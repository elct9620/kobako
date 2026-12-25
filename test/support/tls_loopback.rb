# frozen_string_literal: true

require "openssl"
require "socket"

# Certificates a test issues for itself, and a loopback TLS server presenting
# one, for the HTTPS journeys a Mock trusting the test's own CA takes.
module TlsLoopback
  # The name each server certificate here certifies.
  SERVER_NAME = "app.test"

  def tls_key = OpenSSL::PKey::EC.generate("prime256v1")

  # A CA, and the certificate and key it issued for SERVER_NAME.
  def issued_by_a_ca
    ca_key = tls_key
    ca = sign(blank_certificate("ca", ca_key, "CA:TRUE"), ca_key)
    server_key = tls_key
    cert = blank_certificate(SERVER_NAME, server_key, "CA:FALSE", ca)
    [ca, sign(cert, ca_key, issuer: ca, name: SERVER_NAME), server_key]
  end

  # A certificate for SERVER_NAME over +key+, signed by itself and marked
  # a CA, as `openssl req -x509` writes by default.
  def self_signed_as_a_ca(key)
    sign(blank_certificate(SERVER_NAME, key, "CA:TRUE"), key, name: SERVER_NAME)
  end

  # A loopback TLS server presenting +cert+ over +key+, handed to +serve+,
  # which answers one request with "ok" if none is given. A client refusing
  # the handshake ends it, which the server lets go.
  def with_tls_server(cert, key, serve: method(:answer_ok))
    tcp = TCPServer.new("127.0.0.1", 0)
    server = OpenSSL::SSL::SSLServer.new(tcp, tls_context(cert, key))
    thread = Thread.new { serve.call(server) }
    yield tcp.addr[1]
  ensure
    thread&.join(5)
    tcp&.close
  end

  # Take one connection to +server+, read its request, and answer "ok".
  def answer_ok(server)
    client = server.accept
    client.gets("\r\n\r\n")
    client.write("HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok")
    client.close
  rescue OpenSSL::SSL::SSLError, IOError, SystemCallError
    nil
  end

  def tls_context(cert, key)
    OpenSSL::SSL::SSLContext.new.tap do |context|
      context.cert = cert
      context.key = key
    end
  end

  private

  # An unsigned certificate for +subject+ over +key+, issued by +issuer+ or
  # itself, with +constraints+ as its basicConstraints.
  def blank_certificate(subject, key, constraints, issuer = nil)
    OpenSSL::X509::Certificate.new.tap do |cert|
      cert.version = 2
      cert.serial = OpenSSL::BN.rand(64)
      cert.subject = OpenSSL::X509::Name.parse("/CN=#{subject}")
      cert.issuer = (issuer || cert).subject
      cert.public_key = key
      cert.add_extension(OpenSSL::X509::ExtensionFactory.new.create_extension("basicConstraints", constraints, true))
    end
  end

  # Sign +cert+ with +key+ for the next hour, as +issuer+ or itself,
  # certifying +name+ if given.
  def sign(cert, key, issuer: cert, name: nil)
    cert.not_before = Time.now - 60
    cert.not_after = Time.now + 3600
    if name
      factory = OpenSSL::X509::ExtensionFactory.new(issuer, cert)
      cert.add_extension(factory.create_extension("subjectAltName", "DNS:#{name}"))
    end
    cert.sign(key, "SHA256")
  end
end
