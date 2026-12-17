# frozen_string_literal: true

# The platform a workload runs on, standing in for what GitHub or Cloudflare
# provides together with AWS: an OpenID Connect issuer, a relying party that
# trusts it, and the network between them. Everything runs on this machine:
# a CA made for the run, the issuer over TLS on a local port, OpenBao in a
# dev-mode container, and a Network Mock routing the guest to it.

require "fileutils"
require "json"
require "net/http"
require "openssl"
require "securerandom"
require "socket"
require "tmpdir"

module Workload
  # The name the guest reaches OpenBao by; the Mock routes it to the
  # container.
  VAULT_HOST = "vault.example.com"
  # The name OpenBao reaches the issuer by, from inside its container.
  ISSUER_HOST = "host.docker.internal"

  # The issuer, OpenBao trusting it, and the network the guest reaches
  # OpenBao through. Platform.start yields one and tears it down after.
  class Platform
    attr_reader :issuer, :vault, :network

    def self.start
      platform = new
      yield platform
    ensure
      platform&.close
    end

    def initialize
      authority = Authority.new
      @issuer = Issuer.new(authority)
      @vault = OpenBao.new(authority)
      @vault.trust(@issuer)
      @network = route(authority)
    end

    def close
      @vault&.close
      @issuer&.close
    end

    private

    def route(authority)
      Kobako::Network::Mock.new(trusted_ca: authority.pem).tap do |network|
        network.resolve(VAULT_HOST, to: "93.184.216.34")
        network.route("93.184.216.34", 443, to: ["127.0.0.1", @vault.port])
      end
    end
  end

  # A CA made for this run, and the certificates it issues. OpenBao trusts it
  # for the issuer, and the Mock trusts it in place of the OS's store.
  class Authority
    attr_reader :pem

    def initialize
      @key = OpenSSL::PKey::EC.generate("prime256v1")
      @cert = certificate(@key, "/CN=Workload Example CA", nil,
                          "basicConstraints" => ["CA:TRUE", true], "keyUsage" => ["keyCertSign,cRLSign", true])
      @cert.sign(@key, "SHA256")
      @pem = @cert.to_pem
    end

    # A key and a certificate naming each of +names+, a DNS name or an
    # address.
    def issue(*names)
      key = OpenSSL::PKey::EC.generate("prime256v1")
      alt = names.map { |name| name.match?(/\A[\d.]+\z/) ? "IP:#{name}" : "DNS:#{name}" }.join(",")
      cert = certificate(key, "/CN=#{names.first}", @cert,
                         "basicConstraints" => ["CA:FALSE", true], "subjectAltName" => [alt, false],
                         "extendedKeyUsage" => ["serverAuth", false])
      cert.sign(@key, "SHA256")
      [key, cert]
    end

    # A server context whose certificate names +host+.
    def context_for(host)
      key, cert = issue(host)
      OpenSSL::SSL::SSLContext.new.tap do |context|
        context.key = key
        context.cert = cert
      end
    end

    # A certificate store trusting this CA alone.
    def store = OpenSSL::X509::Store.new.tap { |store| store.add_cert(OpenSSL::X509::Certificate.new(@pem)) }

    private

    def certificate(key, subject, issuer, extensions)
      cert = unsigned(OpenSSL::X509::Name.parse(subject), issuer)
      cert.public_key = key
      factory = OpenSSL::X509::ExtensionFactory.new(issuer || cert, cert)
      extensions.each { |name, (value, critical)| cert.add_extension(factory.create_extension(name, value, critical)) }
      cert
    end

    def unsigned(subject, issuer)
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

  # The platform's identity provider: it signs each run's token and serves
  # the OpenID Connect discovery document and key set a relying party
  # verifies those tokens with. It listens on every interface because
  # OpenBao reaches it from inside its container.
  class Issuer
    KID = "run-signer"

    attr_reader :url

    def initialize(authority)
      @signer = OpenSSL::PKey::RSA.new(2048)
      tcp = TCPServer.new("0.0.0.0", 0)
      @url = "https://#{ISSUER_HOST}:#{tcp.addr[1]}"
      @server = OpenSSL::SSL::SSLServer.new(tcp, authority.context_for(ISSUER_HOST))
      @thread = Thread.new { loop { serve(@server) } }
    end

    # A five-minute token naming +claims+' workload for +audience+.
    def token(audience:, **claims)
      now = Time.now.to_i
      header = encode({ alg: "RS256", typ: "JWT", kid: KID })
      payload = encode({ iss: @url, aud: audience, iat: now, nbf: now, exp: now + 300, jti: SecureRandom.uuid,
                         **claims })
      "#{header}.#{payload}.#{b64(@signer.sign("SHA256", "#{header}.#{payload}"))}"
    end

    def close
      @thread.kill
      @server.close
    end

    private

    def documents
      {
        "/.well-known/openid-configuration" => {
          issuer: @url, jwks_uri: "#{@url}/.well-known/jwks.json", response_types_supported: ["id_token"],
          subject_types_supported: ["public"], id_token_signing_alg_values_supported: ["RS256"]
        },
        "/.well-known/jwks.json" => {
          keys: [{ kty: "RSA", use: "sig", alg: "RS256", kid: KID, n: b64(@signer.n.to_s(2)),
                   e: b64(@signer.e.to_s(2)) }]
        }
      }
    end

    def serve(server)
      socket = server.accept
      path = socket.gets.to_s.split[1]
      nil while (line = socket.gets) && line != "\r\n"
      socket.write(response(documents[path]&.to_json))
    rescue OpenSSL::SSL::SSLError, SystemCallError
      nil
    ensure
      socket&.close
    end

    def response(body)
      "HTTP/1.1 #{body ? "200 OK" : "404 Not Found"}\r\nContent-Type: application/json\r\n" \
        "Content-Length: #{body.to_s.bytesize}\r\nConnection: close\r\n\r\n#{body}"
    end

    def encode(value) = b64(value.to_json)
    # Base64url without padding, as RFC 7515 encodes a JWT's parts.
    def b64(bytes) = [bytes].pack("m0").tr("+/", "-_").delete("=")
  end

  # OpenBao in a dev-mode container, answering TLS on a loopback port with a
  # certificate the Authority issued, and set up as the relying party: it
  # trusts the issuer, maps a role to who may take it, and holds each
  # tenant's secret.
  class OpenBao
    IMAGE = "openbao/openbao:2.7.3"
    ROOT = "root"
    LISTENER = <<~HCL
      listener "tcp" {
        address       = "0.0.0.0:8300"
        tls_cert_file = "/certs/vault.crt"
        tls_key_file  = "/certs/vault.key"
      }
    HCL

    attr_reader :port

    def initialize(authority)
      @authority = authority
      @name = "workload-identity-#{SecureRandom.hex(4)}"
      @dir = Dir.mktmpdir("workload-identity")
      write_listener
      start
    rescue StandardError
      close
      raise
    end

    # Make +issuer+ the relying party's only issuer, with the role a run may
    # assume and acme's secret for it to read.
    def trust(issuer)
      admin(:post, "sys/auth/jwt", type: "jwt")
      admin(:post, "auth/jwt/config", oidc_discovery_url: issuer.url, bound_issuer: issuer.url,
                                      oidc_discovery_ca_pem: @authority.pem)
      grant_reader(admin(:get, "sys/auth").dig("jwt/", "accessor"))
      admin(:post, "secret/data/tenants/acme", data: { "api_key" => "acme-key" })
    end

    # Exchange +token+ for a client token of +role+: its value and how many
    # seconds it lasts. Raises when OpenBao refuses the identity.
    def login(role, token)
      reply = request(:post, "auth/jwt/login", { role: role, jwt: token })
      auth = reply["auth"] or raise "OpenBao refused role #{role}: #{reply["errors"]&.join("; ")}"
      [auth["client_token"], auth["lease_duration"]]
    end

    def close
      system("docker", "stop", @name, out: File::NULL, err: File::NULL)
      FileUtils.rm_rf(@dir) if @dir
    end

    private

    # The `reader` role: any run of this platform may take it, by its `sub`,
    # and it reads the secret of the tenant its token names, and no other.
    def grant_reader(accessor)
      tenant = "{{identity.entity.aliases.#{accessor}.metadata.tenant}}"
      policy("tenant", %(path "secret/data/tenants/#{tenant}" { capabilities = ["read"] }))
      role("reader", { "sub" => "sandbox:tenant:*" }, "tenant")
    end

    def write_listener
      key, cert = @authority.issue(VAULT_HOST, "127.0.0.1")
      { "vault.key" => key.to_pem, "vault.crt" => cert.to_pem, "listener.hcl" => LISTENER }.each do |name, content|
        # The container's own user reads them through the mount.
        File.write(File.join(@dir, name), content, perm: 0o644)
      end
      File.chmod(0o755, @dir)
    end

    def start
      system("docker", "run", "-d", "--rm", "--name", @name, "-p", "127.0.0.1::8300",
             "--add-host", "#{ISSUER_HOST}:host-gateway", "-v", "#{@dir}:/certs:ro",
             IMAGE, "server", "-dev", "-dev-root-token-id=#{ROOT}", "-config=/certs/listener.hcl",
             out: File::NULL, exception: true)
      @port = Integer(`docker port #{@name} 8300/tcp`.lines.first.split(":").last)
      wait_ready
    end

    def wait_ready
      50.times do
        return if request(:get, "sys/health").key?("initialized")
      rescue SystemCallError, OpenSSL::SSL::SSLError, EOFError
        sleep 0.2
      end
      raise "OpenBao did not start"
    end

    def policy(name, rules) = admin(:put, "sys/policies/acl/#{name}", policy: rules)

    # The identity is registered per tenant, not per run: each distinct
    # +user_claim+ becomes an entity OpenBao keeps, so a run id there would
    # leave one behind for every run. The +sub+ still has to match.
    def role(name, bound_claims, policy)
      admin(:post, "auth/jwt/role/#{name}", role_type: "jwt", user_claim: "tenant", bound_audiences: ["openbao"],
                                            bound_claims_type: "glob", bound_claims: bound_claims,
                                            claim_mappings: { "tenant" => "tenant" }, token_policies: [policy],
                                            token_ttl: "5m")
    end

    def admin(verb, path, body = nil)
      reply = request(verb, path, body, "X-Vault-Token" => ROOT)
      raise "OpenBao #{path}: #{reply["errors"].join("; ")}" if reply["errors"]

      reply
    end

    VERBS = { get: Net::HTTP::Get, post: Net::HTTP::Post, put: Net::HTTP::Put }.freeze
    private_constant :VERBS

    def request(verb, path, body = nil, headers = {})
      req = VERBS.fetch(verb).new("/v1/#{path}", headers)
      req.body = body.to_json if body
      reply = Net::HTTP.start("127.0.0.1", @port, use_ssl: true, cert_store: @authority.store) { |http| http.request(req) }
      reply.body.to_s.empty? ? {} : JSON.parse(reply.body)
    end
  end
end
