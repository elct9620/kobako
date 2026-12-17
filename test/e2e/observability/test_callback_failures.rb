# frozen_string_literal: true

require "test_helper"

# E2E — what a sampled run records when a call into the Host App's Ruby
# fails: a Ruby Filesystem's method raising no errno or one WASI cannot
# carry, and a policy that raises, each refused to the guest and kept on its
# span.
class TestObservabilityCallbackFailures < Minitest::Test
  include E2eGuestHelper
  include NetworkSandboxes
  include CallbackSpans

  # The port a refused connect names; the policy refuses before any dial, and
  # a Mock with no pair stands for the host, so no host port is reached.
  PORT = 8080

  # A Ruby Filesystem whose open fails with no errno.
  class FailsOpen
    def open(_path, _flags) = raise("no disk")
    def stat(_path) = File.stat(__FILE__)
  end

  # @behavior OB-099
  def test_a_ruby_filesystems_failure_with_no_errno_records_the_host_apps_exception
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0).mount("/m", FailsOpen.new)

    value, _, exit = eval_rescuing(sandbox, 'File.read("/m/a.txt")', "filesystem:call", method: "open")

    assert_equal ["Errno::EIO", { exception: ["Errno::EIO", "RuntimeError: no disk"] }], [value, exit&.payload],
                 "a guest's File.read through a Ruby Filesystem whose open raises RuntimeError 'no disk' must " \
                 "rescue Errno::EIO, and close filesystem:call with Errno::EIO and the RuntimeError's class " \
                 "and message"
  end

  # A Ruby Filesystem whose open fails with an errno preview1 has no code for.
  class FailsOpenAsHostDown
    def open(_path, _flags) = raise(Errno::EHOSTDOWN)
    def stat(_path) = File.stat(__FILE__)
  end

  # @behavior OB-108
  def test_a_failure_wasi_renames_for_the_guest_records_the_errno_answered
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0).mount("/m", FailsOpenAsHostDown.new)

    value, _, exit = eval_rescuing(sandbox, 'File.read("/m/a.txt")', "filesystem:call", method: "open")

    assert_equal ["Errno::EIO", "Errno::EHOSTDOWN"], [value, exit&.payload&.dig(:exception, 0)],
                 "a guest's File.read through a Ruby Filesystem whose open raises Errno::EHOSTDOWN must rescue " \
                 "Errno::EIO, as preview1 has no code for it, and close filesystem:call with Errno::EHOSTDOWN"
  end

  # @behavior OB-100
  def test_a_mounts_block_that_raises_closes_its_span_with_what_it_raised
    tmpfs = Kobako::Filesystem::Tmpfs.new
    policy = ->(_path, access) { access == :read ? raise("no policy") : true }
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0).mount("/data", tmpfs, access: :read_write,
                                                                                &policy)
    script = 'File.write("/data/a.txt", "x"); File.read("/data/a.txt")'

    value, _, exit = eval_rescuing(sandbox, script, "mount:policy", access: "read")

    assert_equal ["Errno::EACCES", { allowed: false, exception: ["RuntimeError", "no policy"] }],
                 [value, exit&.payload],
                 "a guest's File.read under a Mount whose block raises RuntimeError 'no policy' must be refused, " \
                 "and close mount:policy with allowed: false and the RuntimeError's class and message"
  end

  # @behavior OB-103
  def test_a_credential_that_raises_closes_its_span_with_what_it_raised
    sandbox = mock_sandbox(mock_resolving({ "api.test" => "93.184.216.34" }), sample_rate: 1.0) do |net|
      net.endpoint "api.test", port: 443
      net.credential(:bearer, placeholder: "kobako-token") { raise "vault down" }
    end

    value, _, exit = eval_rescuing(sandbox, BOUND_HTTPS, "egress:credential")

    assert_equal ["Errno::EACCES", { result: "failed", exception: ["RuntimeError", "vault down"] }],
                 [value, exit&.payload],
                 "a guest's bound HTTPS request whose credential raises RuntimeError 'vault down' must be refused, " \
                 "and close egress:credential with the RuntimeError's class and message"
  end

  # @behavior OB-100
  def test_a_network_policy_that_raises_closes_its_span_with_what_it_raised
    sandbox = loopback_sandbox(PORT, network: Kobako::Network::Mock.new)
              .egress(:raising) { |net| net.policy(:connect) { raise "no policy" } }

    value, _, exit = eval_rescuing(sandbox, %(TCPSocket.new("127.0.0.1", #{PORT})), "egress:policy")

    assert_equal ["Errno::EACCES", { allowed: false, exception: ["RuntimeError", "no policy"] }],
                 [value, exit&.payload],
                 "a guest's TCPSocket.new under a policy(:connect) block raising RuntimeError 'no policy' must " \
                 "be refused, and close egress:policy with allowed: false and the RuntimeError's class and message"
  end
end
