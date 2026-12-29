# frozen_string_literal: true

require "test_helper"

# E2E — a script's HTTPS through a Mock given no CA of its own, which trusts
# the OS's store. Each runs in a child of its own: a process reads that store
# once, and on macOS verifying by it leaves the process unable to fork.
class TestE2ENetworkOsTrustStore < Minitest::Test
  include ChildProcess

  # A server a test's own CA certified, on the loopback +port+ a Mock routes
  # SERVER_NAME to, and a Sandbox dialing through that Mock.
  PRELUDE = <<~RUBY.freeze
    require "kobako"
    require "tempfile"
    require #{TestPaths.source("test/support/tls_loopback.rb").inspect}
    include TlsLoopback

    REQUEST = <<~GUEST
      begin
        Net::HTTP.start(\#{SERVER_NAME.inspect}, 443, use_ssl: true) { |http| http.get("/").body }
      rescue OpenSSL::SSL::SSLError => e
        e.class.to_s
      end
    GUEST

    def sandbox_reaching(port)
      mock = Kobako::Network::Mock.new
      mock.resolve(SERVER_NAME, to: "93.184.216.34")
      mock.route("93.184.216.34", 443, to: ["127.0.0.1", port])
      Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), network: mock)
    end

    ca, cert, key = issued_by_a_ca
  RUBY

  UNKNOWN_TO_THE_STORE = <<~RUBY.freeze
    #{PRELUDE}
    with_tls_server(cert, key) do |port|
      sandbox = sandbox_reaching(port).egress(:web) { |net| net.endpoint SERVER_NAME, port: 443 }
      print sandbox.eval(REQUEST).value
    end
  RUBY

  # @behavior NW-266
  def test_a_mock_trusting_no_ca_refuses_a_test_servers_certificate
    assert_equal "OpenSSL::SSL::SSLError", run_ruby(UNKNOWN_TO_THE_STORE),
                 "an HTTPS request through a Mock given no trusted_ca: must trust the OS's store alone, so a " \
                 "test's own CA certifies nothing and Net::HTTP raises OpenSSL::SSL::SSLError"
  end

  STORE_GONE_AFTER_THE_ENTRY = <<~RUBY.freeze
    #{PRELUDE}
    with_tls_server(cert, key) do |port|
      sandbox = sandbox_reaching(port)
      Tempfile.create("ca") do |store|
        store.write(ca.to_pem)
        store.close
        ENV["SSL_CERT_FILE"] = store.path
        sandbox.egress(:web) { |net| net.endpoint SERVER_NAME, port: 443 }
      end
      ENV.delete("SSL_CERT_FILE")
      print sandbox.eval(REQUEST).value
    end
  RUBY

  # @behavior NW-335
  def test_https_trusts_the_store_as_the_first_egress_entry_found_it
    skip "only Linux names its trust store by SSL_CERT_FILE" unless RUBY_PLATFORM.include?("linux")

    assert_equal "ok", run_ruby(STORE_GONE_AFTER_THE_ENTRY),
                 "an HTTPS request must trust the CA SSL_CERT_FILE held as Sandbox#egress made the first entry, " \
                 "though the Host App took the variable and the file away before the run"
  end
end
