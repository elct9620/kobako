#!/usr/bin/env ruby
# frozen_string_literal: true

# OpenTelemetry demo: every run a Sandbox makes, exported as spans through
# the real OpenTelemetry SDK to any OTLP collector.
#
# The lesson this example encodes
# -------------------------------
# kobako records each run as events, and `Kobako::OpenTelemetry::Subscriber`
# turns them into spans once the run ends. A run called inside a span of
# yours joins that span's trace, so a request's trace shows what its guest
# did:
#
#   POST /orders                       (the Host App's span)
#   └─ sandbox:invocation              (kobako's root)
#      ├─ sandbox:instantiate
#      └─ sandbox:guest
#         ├─ catalog.read              (the guest's own Kobako.instrument)
#         │  ├─ mount:policy
#         │  └─ filesystem:call
#         ├─ Shop::Pricing/total
#         │  └─ service:yield
#         ├─ net:name_lookup
#         ├─ net:connect
#         └─ POST                      (an HTTPS request)
#            └─ egress:credential
#
# Four orders run, one for each way a run ends: a success, a guest that
# raises, a guest past its timeout, and a process that exits with a status.
# The last runs through `Sandbox#open`, which starts a trace of its own.
#
# Everything the guest reaches is local: a Network Mock answers its lookups
# and routes its HTTPS to a TLS server this script runs on loopback.
#
# Usage:
#   docker run --rm -d --name jaeger -p 16686:16686 -p 4318:4318 \
#     jaegertracing/jaeger:2.23.0
#   ruby examples/opentelemetry/app.rb
#   open http://localhost:16686   # service "kobako-example"
#
# OTEL_EXPORTER_OTLP_ENDPOINT points the exporter elsewhere, as the SDK reads
# it. From a clone of the kobako repository, prefix with `bundle exec` so the
# local checkout is used instead of the released gem.

require "bundler/inline"

gemfile do
  source "https://rubygems.org"
  gem "kobako", "~> 0.37.0"
  gem "opentelemetry-sdk", "~> 1.14"
  gem "opentelemetry-exporter-otlp", "~> 0.37"
end

require "kobako"
require "openssl"
require "stringio"
require "opentelemetry/sdk"
require "opentelemetry-exporter-otlp"

# Example pieces are nested under Shop so the file carries a single
# top-level constant and reads top-down.
module Shop
  # The token the payment API expects. The guest only ever holds its
  # placeholder; kobako swaps the real value in on the way out.
  API_TOKEN = "sk_live_example"

  # A CA made for this run, and a certificate it issues for one host. The
  # Mock trusts the CA in place of the OS's store.
  class Authority
    attr_reader :pem

    def initialize
      @key = OpenSSL::PKey::EC.generate("prime256v1")
      @cert = certificate(@key, "/CN=Shop Example CA", nil,
                          "basicConstraints" => ["CA:TRUE", true], "keyUsage" => ["keyCertSign,cRLSign", true])
      @cert.sign(@key, "SHA256")
      @pem = @cert.to_pem
    end

    # A server context whose certificate names +host+.
    def context_for(host)
      key = OpenSSL::PKey::EC.generate("prime256v1")
      cert = certificate(key, "/CN=#{host}", @cert,
                         "basicConstraints" => ["CA:FALSE", true], "subjectAltName" => ["DNS:#{host}", false],
                         "extendedKeyUsage" => ["serverAuth", false])
      cert.sign(@key, "SHA256")
      OpenSSL::SSL::SSLContext.new.tap do |context|
        context.key = key
        context.cert = cert
      end
    end

    private

    def certificate(key, subject, issuer, extensions)
      cert = generate_cert(OpenSSL::X509::Name.parse(subject), issuer)
      cert.public_key = key
      factory = OpenSSL::X509::ExtensionFactory.new(issuer || cert, cert)
      extensions.each { |name, (value, critical)| cert.add_extension(factory.create_extension(name, value, critical)) }
      cert
    end

    def generate_cert(subject, issuer)
      OpenSSL::X509::Certificate.new.tap do |cert|
        cert.version = 2
        cert.serial = rand(1..(2**64))
        cert.subject = subject
        cert.issuer = issuer&.subject || subject
        cert.not_before = Time.now - 60
        cert.not_after = Time.now + 3600
      end
    end
  end

  # The payment API the guest calls, served over TLS on loopback. It records
  # whether each request carried the real token, never the token itself.
  class PaymentApi
    attr_reader :port, :token_checks

    def initialize(context)
      tcp = TCPServer.new("127.0.0.1", 0)
      @port = tcp.addr[1]
      @server = OpenSSL::SSL::SSLServer.new(tcp, context)
      @token_checks = []
      @thread = Thread.new { loop { answer(@server.accept) } }
    end

    def close
      @thread.kill
      @server.close
    end

    private

    # One request, one answer, then close.
    def answer(socket)
      headers = read_headers(socket)
      socket.read(headers.fetch("content-length", "0").to_i)
      @token_checks << (headers["authorization"] == "Bearer #{API_TOKEN}")
      socket.write("HTTP/1.1 201 Created\r\nContent-Length: 7\r\nConnection: close\r\n\r\ncharged")
    rescue OpenSSL::SSL::SSLError, IOError, SystemCallError
      nil
    ensure
      socket&.close
    end

    def read_headers(socket)
      socket.gets
      headers = {}
      while (line = socket.gets) && line != "\r\n"
        name, value = line.split(":", 2)
        headers[name.downcase] = value.strip
      end
      headers
    end
  end

  # The price list, a Filesystem written in Ruby: every read the guest makes
  # re-enters this object, and its trace shows each as a filesystem:call.
  class Catalog
    Stat = Data.define(:size, :ino, :directory) do
      def directory? = directory
    end

    FILES = {
      "prices.csv" => "tea,450\ncake,620\n",
      "costs.csv" => "tea,120\ncake,210\n"
    }.freeze

    def open(path, _flags)
      StringIO.new(FILES.fetch(path) { raise Errno::ENOENT, path })
    end

    def stat(path)
      return Stat.new(0, 1, true) if path.empty?

      body = FILES.fetch(path) { raise Errno::ENOENT, path }
      Stat.new(body.bytesize, FILES.keys.index(path) + 2, false)
    end

    def children(_path) = FILES.keys
  end

  # A Service the guest calls with a block, yielding each line back to it.
  class Pricing
    def total(lines, &block) = lines.sum(&block)
  end

  # The guest's entrypoint, preloaded once and run for each order.
  CHECKOUT = <<~MRUBY
    Checkout = lambda do |order|
      prices = Kobako.instrument("catalog.read", file: "prices.csv") do |payload|
        rows = File.read("/catalog/prices.csv").split("\\n")
        payload[:rows] = rows.size
        rows.each_with_object({}) do |row, table|
          sku, cents = row.split(",")
          table[sku] = cents.to_i
        end
      end

      # The mount's policy lets the guest read prices, never costs.
      begin
        File.read("/catalog/costs.csv")
      rescue Errno::EACCES
      end

      # An unknown SKU raises KeyError inside the block the Service yields to.
      total = Shop::Pricing.total(order["lines"]) do |line|
        prices.fetch(line["sku"]) * line["qty"]
      end

      # The ledger is a raw TCP service, so the guest looks its name up and
      # dials it itself; it refuses, and the guest goes on without it.
      begin
        TCPSocket.new("ledger.example.com", 7000).close
      rescue SystemCallError
      end

      http = Net::HTTP.new("api.example.com", 443)
      http.use_ssl = true
      response = http.post("/v1/charges", "amount=\#{total}",
                           "Authorization" => "Bearer API_TOKEN")

      # An order flagged slow spins until its timeout ends the run.
      Kobako.instrument("report.build") { loop {} } if order["slow"]

      { "total" => total, "status" => response.code }
    end
  MRUBY

  # A script run as a process, ending with the status its argument names.
  REFUND = <<~MRUBY
    amount = ARGV.fetch(0).to_i
    Kobako.instrument("refund.check", amount:) { amount <= 1000 } or exit 3
    puts "refunded \#{amount}"
  MRUBY

  ORDERS = {
    "paid" => { "lines" => [{ "sku" => "tea", "qty" => 2 }, { "sku" => "cake", "qty" => 1 }] },
    "unknown sku" => { "lines" => [{ "sku" => "scone", "qty" => 1 }] },
    "slow" => { "lines" => [{ "sku" => "tea", "qty" => 1 }], "slow" => true }
  }.freeze
end

OpenTelemetry::SDK.configure do |c|
  c.service_name = ENV.fetch("OTEL_SERVICE_NAME", "kobako-example")
  c.add_span_processor(OpenTelemetry::SDK::Trace::Export::BatchSpanProcessor.new(
                         OpenTelemetry::Exporter::OTLP::Exporter.new
                       ))
end
Kobako.subscribe(Kobako::OpenTelemetry::Subscriber.new)
tracer = OpenTelemetry.tracer_provider.tracer("shop")

authority = Shop::Authority.new
api = Shop::PaymentApi.new(authority.context_for("api.example.com"))
network = Kobako::Network::Mock.new(trusted_ca: authority.pem)
network.resolve("api.example.com", to: "93.184.216.34")
network.route("93.184.216.34", 443, to: ["127.0.0.1", api.port])
network.resolve("ledger.example.com", to: "93.184.216.35")
network.refuse("93.184.216.35", 7000, Errno::ECONNREFUSED)

sandbox = Kobako::Sandbox.new(network:, timeout: 1.0)
sandbox.bind("Shop::Pricing", Shop::Pricing.new)
sandbox.mount("/catalog", Shop::Catalog.new) { |path, _access| path == "/catalog/prices.csv" }
sandbox.egress(:payments) do |egress|
  egress.endpoint("api.example.com", port: 443) { |rules| rules.allow("POST", "/v1/charges") }
  egress.endpoint("ledger.example.com", port: 7000, protocol: :tcp)
  egress.policy(:resolve) { |name| name.end_with?(".example.com") }
  egress.policy(:connect) { |_connection| true }
  egress.policy(:request) { |request| request.path.start_with?("/v1/") }
  egress.credential(:bearer, placeholder: "API_TOKEN") { Shop::API_TOKEN }
end
sandbox.preload(code: Shop::CHECKOUT, name: :Checkout)

Shop::ORDERS.each do |label, order|
  tracer.in_span("POST /orders", kind: :server, attributes: { "shop.order" => label }) do
    result = sandbox.run(:Checkout, order).value
    puts "#{label.ljust(12)} #{result.inspect}"
  rescue Kobako::SandboxError, Kobako::ServiceError, Kobako::TrapError => e
    puts "#{label.ljust(12)} #{e.class}: #{e.message.lines.first&.chomp}"
  end
end

# A process starts its own trace: its root span has no parent.
[500, 5000].each do |amount|
  _, out, _, waiter = sandbox.open("-e", Shop::REFUND, amount.to_s, in: :null, err: :capture)
  output = out.read
  puts "#{"refund #{amount}".ljust(12)} exit #{waiter.value.exitstatus} #{output.chomp}"
end

puts "payment API saw the real token: #{api.token_checks.inspect}"
api.close
OpenTelemetry.tracer_provider.shutdown
puts "spans sent to #{ENV.fetch("OTEL_EXPORTER_OTLP_ENDPOINT", "http://localhost:4318")}"
