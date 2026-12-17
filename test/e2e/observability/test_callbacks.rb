# frozen_string_literal: true

require "test_helper"

# E2E — each call a sampled run makes into the Host App's Ruby, recorded as a
# span from what it asked to what Ruby answered: a Ruby Filesystem's method, a
# Mount's block, a network policy, a credential, and a header rewrite, whose
# spans never carry a value.
class TestObservabilityCallbacks < Minitest::Test
  include E2eGuestHelper
  include NetworkSandboxes
  include CallbackSpans

  # The port a refused connect names; the policy refuses before any dial, and
  # a Mock with no pair stands for the host, so no host port is reached.
  PORT = 8080

  # A Ruby Filesystem whose open refuses as EPERM.
  class RefusesOpen
    def open(_path, _flags) = raise(Errno::EPERM)
    def stat(_path) = File.stat(__FILE__)
  end

  # @behavior OB-064
  def test_a_ruby_filesystems_method_is_recorded_from_the_call_to_its_answer
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/m", RefusesOpen.new)
    value, entry, exit = eval_rescuing(sandbox, 'File.read("/m/a.txt")', "filesystem:call", method: "open")

    assert_equal ["Errno::EPERM", { method: "open" }, { exception: %w[Errno::EPERM NotPermitted] }],
                 [value, entry&.payload, exit&.payload],
                 "a guest's File.read through a Ruby Filesystem whose open raises Errno::EPERM must record a " \
                 "filesystem:call span naming open, closed with Errno::EPERM as its exception's class"
  end

  # @behavior OB-065
  def test_a_mounts_block_is_recorded_with_what_it_was_asked_and_its_answer
    tmpfs = Kobako::Filesystem::Tmpfs.new
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/data", tmpfs, access: :read_write) do |_path, access|
      access != :read
    end
    script = 'File.write("/data/a.txt", "x"); File.read("/data/a.txt")'
    value, entry, exit = eval_rescuing(sandbox, script, "mount:policy", access: "read")

    assert_equal ["Errno::EACCES", { path: "/data/a.txt", access: "read" }, { allowed: false }],
                 [value, entry&.payload, exit&.payload],
                 "a guest's File.read under a Mount whose block refuses reads must record a mount:policy span " \
                 "with the path and access asked, closed with allowed: false"
  end

  # @behavior OB-066
  def test_a_network_policy_is_recorded_with_the_hook_it_answered_and_its_answer
    sandbox = loopback_sandbox(PORT, network: Kobako::Network::Mock.new)
    sandbox = sandbox.egress(:refusing) { |net| net.policy(:connect) { false } }
    value, entry, exit = eval_rescuing(sandbox, %(TCPSocket.new("127.0.0.1", #{PORT})), "egress:policy")

    assert_equal ["Errno::EACCES", { hook: "connect", method: "call" }, { allowed: false }],
                 [value, entry&.payload, exit&.payload],
                 "a guest's TCPSocket.new refused by a policy(:connect) block must record a egress:policy span " \
                 "naming the connect hook, closed with allowed: false"
  end

  # The events of a guest's bound HTTPS request to api.test, through the entry
  # the block adds to.
  def bound_events(&build)
    sandbox = mock_sandbox(mock_resolving({ "api.test" => "93.184.216.34" })) do |net|
      net.endpoint "api.test", port: 443
      build.call(net)
    end
    sandbox.eval(format(RESCUING_SCRIPT, script: BOUND_HTTPS)).events
  end

  # The result an egress:credential exit records when the credential's block
  # answers with +value+, and whether any event carries the secret.
  def credential_exit(&value)
    events = bound_events { |net| net.credential(:bearer, placeholder: "kobako-token", &value) }
    [span(events, "egress:credential").last&.payload&.slice(:result), events.inspect.include?("s3cret")]
  end

  # @behavior OB-067
  def test_a_credentials_outcome_is_recorded_without_the_value
    exits = [credential_exit { "s3cret" }, credential_exit { nil }, credential_exit { raise "vault down" }]

    assert_equal [[{ result: "injected" }, false], [{ result: "none" }, false], [{ result: "failed" }, false]], exits,
                 "a bound HTTPS request must close egress:credential with result injected, none, or failed as " \
                 "the block answers a value, nil, or raises, and no event may carry the value"
  end

  # @behavior OB-135
  def test_a_credential_whose_placeholder_is_absent_records_no_span
    asked = false
    sandbox = mock_sandbox(mock_resolving({ "api.test" => "93.184.216.34" })) do |net|
      net.endpoint "api.test", port: 443
      net.credential(:bearer, placeholder: "kobako-token") { asked = true }
    end
    script = BOUND_HTTPS.sub("Bearer kobako-token", "Bearer guest-own")
    events = sandbox.eval(format(RESCUING_SCRIPT, script: script)).events

    assert_equal [false, nil], [asked, span(events, "egress:credential").first],
                 "a bound HTTPS request whose authorization header carries no placeholder must not ask the " \
                 "credential's block, and must record no egress:credential entry"
  end

  # @behavior OB-134
  def test_a_header_rewrite_is_recorded_by_the_names_it_wrote
    events = bound_events { |net| net.headers { { "x-tenant" => "acme-private", "x-drop" => nil } } }

    assert_equal [{ set: ["x-tenant"], removed: ["x-drop"] }, false],
                 [span(events, "egress:headers").last&.payload, events.inspect.include?("acme-private")],
                 "a bound request whose headers block sets x-tenant and removes x-drop must close egress:headers " \
                 "with the names it set and removed, and no event may carry a value"
  end
end
