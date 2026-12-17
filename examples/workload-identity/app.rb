#!/usr/bin/env ruby
# frozen_string_literal: true

# Workload identity demo: each run proves who it is to a secrets store with a
# token its platform signs, as a GitHub Actions job or a Cloudflare Worker
# proves itself to AWS, and the guest never holds a credential.
#
# The lesson this example encodes
# -------------------------------
# In workload identity federation the platform a workload runs on is the
# OpenID Connect issuer: it signs a short-lived token naming the workload,
# and the relying party trusts the issuer, not a shared secret. Here the
# Host App is that platform and each run is a workload:
#
#   Host App (issuer)  ── discovery + JWKS ──►  OpenBao (relying party)
#     │ signs  sub=sandbox:tenant:<tenant>:run:<id>  aud=openbao
#     ▼
#   egress credential ── login(role, token) ──► OpenBao decides the role
#     │ X-Vault-Token, cached until it expires
#     ▼
#   guest's HTTPS request ─────────────────────► secret/data/...
#
# Three grants compose it, each at its own time:
#
#   * `bind("Identity")` declares a fillable Service the guest calls to name
#     the role it assumes, as a workload names the role it asks for;
#   * `ctx.bind` and `ctx.egress` fill it per run with that run's own
#     identity, so no two runs share a token;
#   * the egress credential signs the identity, logs in under the role the
#     guest named, and sets the token on the request as it leaves.
#
# The Host App only says who a run is. Which role that identity may take,
# and what the role may read, is OpenBao's decision, the way an AWS role's
# trust policy decides for a GitHub Actions job. The same agent code runs
# for two tenants: acme reads its own secret, and globex is refused it.
#
# The issuer, OpenBao, and the network between them live in platform.rb:
# a real platform provides them, so this file holds only kobako's part.
#
# Usage (needs Docker, which runs OpenBao):
#   ruby examples/workload-identity/app.rb
#
# From a clone of the kobako repository, prefix with `bundle exec` so the
# local checkout is used instead of the released gem.

require "bundler/inline"

gemfile do
  source "https://rubygems.org"
  gem "kobako", "~> 0.36.0"
end

require "kobako"
require_relative "platform"

# Example pieces are nested under Workload so the file carries a single
# top-level constant and reads top-down.
module Workload
  # One run's identity, kept on the host: the tenant the Host App runs it
  # for, and the role its guest assumed through Identity.
  class Session
    attr_reader :tenant, :run
    attr_accessor :role

    def initialize(tenant)
      @tenant = tenant
      @run = SecureRandom.uuid
    end

    def subject = "sandbox:tenant:#{@tenant}:run:#{@run}"
  end

  # What the guest reaches as `Identity`: naming a role, and nothing of the
  # Session behind it.
  class Identity
    def initialize(session)
      @session = session
    end

    # Name the role the run's requests to OpenBao are made under.
    def assume(role)
      @session.role = role.to_s
      nil
    end
  end

  # The egress credential: it signs the run's identity, logs in under the
  # role the guest assumed, and sets the token on each request to OpenBao.
  # A token is kept per role until shortly before it expires.
  class Credential < Kobako::Egress::Credential
    def initialize(issuer, vault, session)
      super()
      @issuer = issuer
      @vault = vault
      @session = session
      @tokens = {}
    end

    def call(_request)
      role = @session.role or raise "assume a role with Identity.assume before calling OpenBao"
      { "x-vault-token" => token(role) }
    end

    private

    def token(role)
      value, expires_at = @tokens[role]
      return value if value && Time.now < expires_at

      identity = @issuer.token(audience: "openbao", sub: @session.subject, tenant: @session.tenant)
      value, seconds = @vault.login(role, identity)
      @tokens[role] = [value, Time.now + seconds - 30]
      value
    end
  end

  # The egress entry a run is given: the credential for that run alone.
  class Access
    def initialize(credential)
      @credential = credential
    end

    def credentials = [@credential]
  end

  # The code an agent writes: it names a role and sends a plain request,
  # holding no token and naming no tenant of its own.
  AGENT_CODE = <<~RUBY.freeze
    Identity.assume("reader")
    Net::HTTP.get_response(URI("https://#{VAULT_HOST}/v1/secret/data/tenants/acme")).code
  RUBY

  # What the guest may send OpenBao: reads of secrets alone. A token's
  # holder may read the token back, as `auth/token/lookup-self` answers it
  # in the body, so the credential is set only on requests the rules let
  # through.
  def self.reach(egress)
    egress.endpoint(VAULT_HOST, port: 443) { |rules| rules.allow("GET", "/v1/secret/data/**") }
  end
end

Workload::Platform.start do |platform|
  sandbox = Kobako::Sandbox.new(network: platform.network, timeout: 5.0)
  sandbox.bind("Identity") # fillable: each run binds its own
  sandbox.egress(:vault) { |egress| Workload.reach(egress) }

  # The same code runs for two tenants. Only the identity the host gives
  # each run differs, and so does what OpenBao lets it read.
  %w[acme globex].each do |tenant|
    session = Workload::Session.new(tenant)
    credential = Workload::Credential.new(platform.issuer, platform.vault, session)
    status = sandbox.eval(Workload::AGENT_CODE) do |ctx|
      ctx.bind("Identity", Workload::Identity.new(session))
      ctx.egress(:vault, Workload::Access.new(credential)) { |egress| Workload.reach(egress) }
    end.value
    puts "#{tenant} reads tenants/acme -> #{status}"
  end
end
