# frozen_string_literal: true

require "test_helper"

# E2E — what a sampled run records when a call into the Host App's Ruby
# fails: a Ruby Filesystem's method raising no errno, and a policy that
# raises, each refused to the guest and kept on its span.
class TestObservabilityCallbackFailures < Minitest::Test
  include E2eGuestHelper
  include NetworkLoopback
  include NetworkSandboxes

  # A Ruby Filesystem whose open fails with no errno.
  class FailingFilesystem
    def open(_path, _flags) = raise("no disk")
    def stat(_path) = File.stat(__FILE__)
  end

  RESCUED = <<~RUBY
    begin
      %<script>s
    rescue SystemCallError => e
      e.class.to_s
    end
  RUBY

  # What the guest rescued running +script+, and the exit payload of the
  # first +name+ span whose entry holds each of +asked+.
  def rescued(sandbox, script, name, **asked)
    execution = sandbox.eval(format(RESCUED, script: script))
    [execution.value, exit_of(execution.events, entry_of(execution.events, name, asked))&.payload]
  end

  def entry_of(events, name, asked)
    events.find { |event| event.name == name && event.phase == :entry && asked <= event.payload }
  end

  def exit_of(events, entry)
    events.find { |event| event.phase == :exit && event.id == entry&.id }
  end

  # @behavior OB-099
  def test_a_ruby_filesystems_failure_with_no_errno_records_the_host_apps_exception
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0).mount("/m", FailingFilesystem.new)

    assert_equal ["Errno::EIO", { exception: ["Errno::EIO", "RuntimeError: no disk"] }],
                 rescued(sandbox, 'File.read("/m/a.txt")', "filesystem:call", method: "open"),
                 "a guest's File.read through a Ruby Filesystem whose open raises RuntimeError 'no disk' must " \
                 "rescue Errno::EIO, and close filesystem:call with Errno::EIO and the RuntimeError's class " \
                 "and message"
  end

  # @behavior OB-100
  def test_a_mounts_block_that_raises_closes_its_span_with_what_it_raised
    tmpfs = Kobako::Filesystem::Tmpfs.new
    policy = ->(_path, access) { access == :read ? raise("no policy") : true }
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0).mount("/data", tmpfs, access: :read_write,
                                                                                &policy)
    script = 'File.write("/data/a.txt", "x"); File.read("/data/a.txt")'

    assert_equal ["Errno::EACCES", { allowed: false, exception: ["RuntimeError", "no policy"] }],
                 rescued(sandbox, script, "mount:policy", access: "read"),
                 "a guest's File.read under a Mount whose block raises RuntimeError 'no policy' must be refused, " \
                 "and close mount:policy with allowed: false and the RuntimeError's class and message"
  end

  # @behavior OB-103
  def test_a_credential_that_raises_closes_its_span_with_what_it_raised
    sandbox = mock_sandbox(mock_resolving({ "api.test" => "93.184.216.34" }), sample_rate: 1.0) do |net|
      net.endpoint "api.test", port: 443
      net.credential(:bearer, placeholder: "kobako-token") { raise "vault down" }
    end
    script = 'Net::HTTP.start("api.test", 443, use_ssl: true) { |http| http.get("/", { "Authorization" => ' \
             '"Bearer kobako-token" }) }'

    assert_equal ["Errno::EACCES", { exception: ["RuntimeError", "vault down"] }],
                 rescued(sandbox, script, "network:credential"),
                 "a guest's bound HTTPS request whose credential raises RuntimeError 'vault down' must be refused, " \
                 "and close network:credential with the RuntimeError's class and message"
  end

  # @behavior OB-100
  def test_a_network_policy_that_raises_closes_its_span_with_what_it_raised
    with_listening_server do |port|
      sandbox = loopback_sandbox(port).network(:raising) { |net| net.policy(:connect) { raise "no policy" } }

      assert_equal ["Errno::EACCES", { allowed: false, exception: ["RuntimeError", "no policy"] }],
                   rescued(sandbox, %(TCPSocket.new("127.0.0.1", #{port})), "network:policy"),
                   "a guest's TCPSocket.new under a policy(:connect) block raising RuntimeError 'no policy' must " \
                   "be refused, and close network:policy with allowed: false and the RuntimeError's class and message"
    end
  end
end
