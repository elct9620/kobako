# frozen_string_literal: true

require "test_helper"

# E2E — a script's HTTPS through a Mock trusting a test's own CA: the host
# ends TLS against the Mock's roots alone, so a loopback server the test
# certifies answers, and one the roots do not certify fails as CRuby's does.
class TestE2ENetworkMockHttps < Minitest::Test
  include E2eGuestHelper
  include NetworkSandboxes
  include TlsLoopback
  include ChildProcess

  PUBLIC = "93.184.216.34"

  REQUEST = <<~RUBY
    begin
      Net::HTTP.start(%<name>p, 443, use_ssl: true) { |http| http.get("/").body }
    rescue OpenSSL::SSL::SSLError => e
      e.class.to_s
    end
  RUBY

  # What the script's HTTPS request to SERVER_NAME reads through +mock+,
  # routed to the loopback +port+.
  def request_through(mock, port)
    mock.resolve(SERVER_NAME, to: PUBLIC)
    mock.route(PUBLIC, 443, to: ["127.0.0.1", port])
    sandbox = mock_sandbox(mock) { |net| net.endpoint SERVER_NAME, port: 443 }
    sandbox.eval(format(REQUEST, name: SERVER_NAME)).value
  end

  # @behavior NW-266
  def test_a_mock_trusting_the_servers_ca_reads_its_response
    ca, cert, key = issued_by_a_ca
    with_tls_server(cert, key) do |port|
      assert_equal "ok", request_through(Kobako::Network::Mock.new(trusted_ca: ca.to_pem), port),
                   "an HTTPS request through a Mock given trusted_ca: must read the response of a server " \
                   "that CA certified"
    end
  end

  # The OS's store verifies in a child of its own: on macOS the system's
  # verifying leaves its process unable to fork, as the suite's later tests do.
  OS_STORE = <<~RUBY.freeze
    require "kobako"
    require #{TestPaths.source("test/support/tls_loopback.rb").inspect}
    include TlsLoopback
    _, cert, key = issued_by_a_ca
    with_tls_server(cert, key) do |port|
      mock = Kobako::Network::Mock.new
      mock.resolve(SERVER_NAME, to: #{PUBLIC.inspect})
      mock.route(#{PUBLIC.inspect}, 443, to: ["127.0.0.1", port])
      sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), network: mock)
                               .egress(:web) { |net| net.endpoint SERVER_NAME, port: 443 }
      print sandbox.eval(format(#{REQUEST.inspect}, name: SERVER_NAME)).value
    end
  RUBY

  # @behavior NW-266
  def test_a_mock_trusting_no_ca_refuses_a_test_servers_certificate
    assert_equal "OpenSSL::SSL::SSLError", run_ruby(OS_STORE),
                 "an HTTPS request through a Mock given no trusted_ca: must trust the OS's store alone, so a " \
                 "test's own CA certifies nothing and Net::HTTP raises OpenSSL::SSL::SSLError"
  end

  # @behavior NW-266
  def test_a_self_signed_ca_certificate_never_ends_a_chain
    key = tls_key
    cert = self_signed_as_a_ca(key)
    with_tls_server(cert, key) do |port|
      assert_equal "OpenSSL::SSL::SSLError", request_through(Kobako::Network::Mock.new(trusted_ca: cert.to_pem), port),
                   "an HTTPS request to a server presenting its own self-signed CA certificate must raise " \
                   "OpenSSL::SSL::SSLError even when the Mock trusts that certificate, as a CA's never ends a chain"
    end
  end

  SILENT_SERVER = <<~RUBY.freeze
    http = Net::HTTP.new("#{TlsLoopback::SERVER_NAME}", 443)
    http.use_ssl = true
    http.open_timeout = 0.1
    http.read_timeout = 1
    begin
      http.get("/")
    rescue Timeout::Error => e
      e.class.to_s
    end
  RUBY

  # The kernel's backlog takes the connect, and nothing answers over it.
  # @behavior NW-303
  def test_a_server_that_never_answers_tls_raises_net_open_timeout
    server = TCPServer.new("127.0.0.1", 0)
    mock = Kobako::Network::Mock.new
    mock.resolve(SERVER_NAME, to: PUBLIC)
    mock.route(PUBLIC, 443, to: ["127.0.0.1", server.addr[1]])
    sandbox = mock_sandbox(mock) { |net| net.endpoint SERVER_NAME, port: 443 }

    assert_equal "Net::OpenTimeout", sandbox.eval(SILENT_SERVER).value,
                 "Net::HTTP#get over TLS to a server that accepts and never answers must raise Net::OpenTimeout " \
                 "by open_timeout, as CRuby's bounds the handshake, rather than wait on read_timeout"
  ensure
    server&.close
  end

  # @behavior NW-266
  def test_a_trusted_ca_holding_no_root_raises_argument_error
    garbage = "-----BEGIN CERTIFICATE-----\nAQID\n-----END CERTIFICATE-----\n"
    raised = ["not a certificate", garbage].map do |pem|
      Kobako::Network::Mock.new(trusted_ca: pem)
    rescue ArgumentError => e
      e.class
    end
    assert_equal [ArgumentError, ArgumentError], raised,
                 "Mock.new must raise ArgumentError for trusted_ca: text holding no certificate, and for a " \
                 "certificate no root can be"
  end
end
