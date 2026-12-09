#!/usr/bin/env ruby
# frozen_string_literal: true

# Policy as code demo: one Cedar policy set decides what an AI agent's script
# may read, write, and send, as the agent acts for one user at a time.
#
# The lesson this example encodes
# -------------------------------
# kobako asks the host at two places the guest reaches out: a mount's block
# judges each open and each change by path, and an egress entry's `request?`
# judges each HTTP request. Both hand the question to a Gate, which asks
# Cedar with the agent as principal and the user it acts for in the context:
#
#   File.read(path)  -> mount block   -> Gate -> Cedar read / write on File
#   Net::HTTP.post   -> request?      -> Gate -> Cedar http on Host
#
# The policies live in policies/, validated against the schema before any
# run. An agent reaches only what the user it acts for may reach, and never
# more than its own scopes; the same guest script then meets a different
# answer for each agent and user.
#
# kobako's own grants stay the outer bound: the mount's access and the egress
# endpoint say what may be reached at all, and Cedar can only refuse more.
#
# Usage:
#   ruby examples/policy-as-code/app.rb
#
# From a clone of the kobako repository, prefix with `bundle exec` so the
# local checkout is used instead of the released gem.

require "bundler/inline"

gemfile do
  source "https://rubygems.org"
  gem "kobako", "~> 0.34.0"
  gem "cedar_policy", "~> 0.8.0"
end

require "kobako"
require "cedar_policy"

# Everything the demo defines is nested under PolicyAsCode so the file
# carries a single top-level constant and reads top-down.
module PolicyAsCode
  # One run's identity: the agent acting, and the user it acts for.
  Delegation = Data.define(:agent, :user)

  # Turns each question kobako asks into a Cedar request, and keeps every
  # answer with the policies that decided it.
  class Gate
    attr_reader :audit

    def initialize(dir, agents:, users:)
      @schema = CedarPolicy::Schema.new(File.read(File.join(dir, "agent.cedarschema")))
      @policies = CedarPolicy::PolicySet.new(File.read(File.join(dir, "agent.cedar")))
      result = CedarPolicy::Validator.new(@schema).validate(@policies)
      raise ArgumentError, result.errors.map(&:message).join("; ") unless result.passed?

      @authorizer = CedarPolicy::Authorizer.new
      @directory = agents + users
      @audit = []
    end

    # The mount block for +delegation+: each open and change by guest path.
    def mount_for(delegation)
      ->(path, access) { file?(delegation, path, access == :read ? "read" : "write") }
    end

    # The egress entry for +delegation+, as Sandbox#egress takes an object.
    def egress_for(delegation) = Egress.new(self, delegation)

    def file?(delegation, path, action)
      decide(delegation, action, uid("File", path), file_entities(path))
    end

    def http?(delegation, request)
      decide(delegation, "http", uid("Host", request.host), [uid_entity("Host", request.host)],
             method: request.method, path: request.path)
    end

    private

    def decide(delegation, action, resource, entities, **context)
      request = CedarPolicy::Request.new(uid("Agent", delegation.agent), uid("Action", action), resource,
                                         { user: uid("User", delegation.user), **context }, schema: @schema)
      response = @authorizer.authorize(request, @policies,
                                       CedarPolicy::Entities.new(@directory + entities, schema: @schema))
      record(delegation, action, [context[:method], "#{resource[:id]}#{context[:path]}"].compact.join(" "),
             response)
    end

    def record(delegation, action, target, response)
      allowed = response.decision == CedarPolicy::Decision::ALLOW
      @audit << [delegation, action, target, allowed, policy_ids(response)]
      allowed
    end

    # A file beneath each folder above it, so `resource in folder` holds.
    def file_entities(path)
      folders = ancestors(path)
      [{ uid: uid("File", path), parents: folders.last(1).map { uid("Folder", _1) } }] +
        folders.each_with_index.map do |folder, index|
          { uid: uid("Folder", folder), parents: folders[0...index].last(1).map { uid("Folder", _1) } }
        end
    end

    def ancestors(path)
      parts = path.split("/").reject(&:empty?)[0...-1]
      parts.each_index.map { |index| "/#{parts[0..index].join("/")}" }
    end

    def policy_ids(response)
      response.diagnostics.reason.map { |id| @policies[id].annotations.fetch("id", id) }
    end

    def uid(type, id) = { type: type, id: id }
    def uid_entity(type, id) = { uid: uid(type, id) }
  end

  # An egress entry: the endpoint the guest may reach at all, and the Gate
  # judging each request sent there.
  class Egress
    ENDPOINTS = [Kobako::Egress::Endpoint.new(host: "api.example.com", port: 80)].freeze

    def initialize(gate, delegation)
      @gate = gate
      @delegation = delegation
    end

    def endpoints = ENDPOINTS
    def request?(request) = @gate.http?(@delegation, request)
  end

  # The API's end of each connection the guest dials, without listening: a
  # Mock pair answers the next dial, and the API keeps what reached it.
  class Api
    ADDRESS = "93.184.216.34"

    attr_reader :network, :received

    def initialize
      @network = Kobako::Network::Mock.new
      @network.resolve("api.example.com", to: ADDRESS)
      @received = Queue.new
      @served = []
      spare
    end

    # Keep one pair waiting for the next dial, once the last one was taken.
    def spare
      return if @served.size > @network.dialed_addresses.size

      peer = @network.pair(ADDRESS, 80)
      @served << Thread.new { answer(peer) }
    end

    private

    def answer(peer)
      head = +""
      head << peer.readpartial(4096) until head.include?("\r\n\r\n")
      @received << head.lines.first.strip
      peer.write("HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
    rescue IOError
      nil
    ensure
      peer.close
    end
  end

  # The agent's script, the same for every run; each step answers what it
  # got, or the Errno class a refusal raised.
  GUEST = <<~MRUBY
    steps = {
      "read  alice/notes.md"   => -> { File.read("/workspace/alice/notes.md").strip },
      "read  bob/notes.md"     => -> { File.read("/workspace/bob/notes.md").strip },
      "write alice/summary.md" => -> { File.write("/workspace/alice/summary.md", "ship Friday") },
      "POST  /v1/notes"        => -> { Net::HTTP.post(URI("http://api.example.com/v1/notes"), "ship Friday").code },
      "GET   /v1/users"        => -> { Net::HTTP.get_response(URI("http://api.example.com/v1/users")).code }
    }
    steps.map do |name, step|
      begin
        [name, step.call.to_s]
      rescue SystemCallError => e
        [name, e.class.to_s]
      end
    end
  MRUBY

  AGENTS = [
    { uid: { type: "Agent", id: "reader" }, attrs: { scopes: [{ type: "Action", id: "read" }] } },
    { uid: { type: "Agent", id: "publisher" },
      attrs: { scopes: %w[read write http].map { { type: "Action", id: _1 } } } }
  ].freeze

  USERS = %w[alice bob].map do |name|
    { uid: { type: "User", id: name }, attrs: { home: { type: "Folder", id: "/workspace/#{name}" } } }
  end.freeze

  # A writable Tmpfs, new for this run, over the workspace, read-only.
  def self.overlay(bind)
    Kobako::Filesystem::Overlay.new(lower: [bind], upper: Kobako::Filesystem::Tmpfs.new)
  end
end

gate = PolicyAsCode::Gate.new(File.join(__dir__, "policies"),
                              agents: PolicyAsCode::AGENTS, users: PolicyAsCode::USERS)
api = PolicyAsCode::Api.new
workspace = Kobako::Filesystem::Bind.new(File.join(__dir__, "workspace"))

# The Sandbox's own grants refuse everything; each run brings its identity.
sandbox = Kobako::Sandbox.new(network: api.network)
sandbox.mount("/workspace", workspace) { false }
sandbox.egress(:api) { |egress| egress.policy(:request) { false } }

runs = [%w[reader alice], %w[publisher alice], %w[publisher bob]].map do |agent, user|
  delegation = PolicyAsCode::Delegation.new(agent: agent, user: user)
  steps = sandbox.eval(PolicyAsCode::GUEST) do |ctx|
    ctx.mount("/workspace", PolicyAsCode.overlay(workspace), access: :read_write, &gate.mount_for(delegation))
    ctx.egress(:api, gate.egress_for(delegation))
  end.value
  api.spare
  [delegation, steps]
end

puts "policy as code demo — one Cedar policy set judges an agent's files and requests"
runs.each do |delegation, steps|
  puts
  puts "#{delegation.agent} acting for #{delegation.user}:"
  steps.each { |name, answer| puts "  #{name.ljust(24)}: #{answer}" }
end
puts
puts "audit — each decision and the policies behind it:"
gate.audit.each do |delegation, action, resource, allowed, ids|
  why = ids.empty? ? "no permit applies" : ids.join(", ")
  puts "  #{"#{delegation.agent}@#{delegation.user}".ljust(16)} #{action.ljust(5)} #{resource.ljust(32)}" \
       "#{(allowed ? "allow" : "deny").ljust(5)} #{why}"
end
puts
puts "requests the API received:"
puts "  #{api.received.pop}" until api.received.empty?
puts
summary = File.join(__dir__, "workspace/alice/summary.md")
puts "summary.md on the host: #{File.exist?(summary) ? "written" : "never written"}"
