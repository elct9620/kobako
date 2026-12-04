# frozen_string_literal: true

require "test_helper"

# E2E — each call a sampled run makes into the Host App's Ruby, recorded as a
# span from what it asked to what Ruby answered: a Ruby Filesystem's method, a
# Mount's block, a network policy, and a credential's value, whose span never
# carries the value.
class TestObservabilityCallbacks < Minitest::Test
  include E2eGuestHelper
  include NetworkLoopback
  include NetworkSandboxes

  # A Ruby Filesystem whose open refuses as EPERM.
  class RefusingFilesystem
    def open(_path, _flags) = raise(Errno::EPERM)
    def stat(_path) = File.stat(__FILE__)
  end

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

  def span(events, name, **asked)
    entry = events.find { |event| entry_of?(event, name, asked) }
    [entry, events.find { |event| event.phase == :exit && event.id == entry&.id }]
  end

  # Whether +event+ opens a +name+ span whose payload holds each of +asked+.
  def entry_of?(event, name, asked)
    event.name == name && event.phase == :entry && asked <= event.payload
  end

  def rescued(sandbox, script, name, **asked)
    execution = sandbox.eval(format(RESCUED, script: script))
    [execution.value, *span(execution.events, name, **asked)]
  end

  # @behavior OB-064
  def test_a_ruby_filesystems_method_is_recorded_from_the_call_to_its_answer
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/m", RefusingFilesystem.new)
    value, entry, exit = rescued(sandbox, 'File.read("/m/a.txt")', "filesystem:call", method: "open")

    assert_equal ["Errno::EPERM", { method: "open" }, { exception: %w[Errno::EPERM NotPermitted] }],
                 [value, entry&.payload, exit&.payload],
                 "a guest's File.read through a Ruby Filesystem whose open raises Errno::EPERM must record a " \
                 "filesystem:call span naming open, closed with Errno::EPERM as its exception's class"
  end

  # @behavior OB-099
  def test_a_ruby_filesystems_failure_with_no_errno_records_the_host_apps_exception
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0).mount("/m", FailingFilesystem.new)
    value, _entry, exit = rescued(sandbox, 'File.read("/m/a.txt")', "filesystem:call", method: "open")

    assert_equal ["Errno::EIO", { exception: ["Errno::EIO", "RuntimeError: no disk"] }],
                 [value, exit&.payload],
                 "a guest's File.read through a Ruby Filesystem whose open raises RuntimeError 'no disk' must " \
                 "rescue Errno::EIO, and close filesystem:call with Errno::EIO and the RuntimeError's class " \
                 "and message"
  end

  # @behavior OB-065
  def test_a_mounts_block_is_recorded_with_what_it_was_asked_and_its_answer
    tmpfs = Kobako::Filesystem::Tmpfs.new
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/data", tmpfs, access: :read_write) do |_path, access|
      access != :read
    end
    script = 'File.write("/data/a.txt", "x"); File.read("/data/a.txt")'
    value, entry, exit = rescued(sandbox, script, "mount:policy", access: "read")

    assert_equal ["Errno::EACCES", { path: "/data/a.txt", access: "read" }, { allowed: false }],
                 [value, entry&.payload, exit&.payload],
                 "a guest's File.read under a Mount whose block refuses reads must record a mount:policy span " \
                 "with the path and access asked, closed with allowed: false"
  end

  # @behavior OB-066
  def test_a_network_policy_is_recorded_with_the_hook_it_answered_and_its_answer
    with_listening_server do |port|
      sandbox = loopback_sandbox(port)
      sandbox = sandbox.network(:refusing) { |net| net.policy(:connect) { false } }
      value, entry, exit = rescued(sandbox, %(TCPSocket.new("127.0.0.1", #{port})), "network:policy")

      assert_equal ["Errno::EACCES", { hook: "connect", method: "call" }, { allowed: false }],
                   [value, entry&.payload, exit&.payload],
                   "a guest's TCPSocket.new refused by a policy(:connect) block must record a network:policy span " \
                   "naming the connect hook, closed with allowed: false"
    end
  end

  BOUND_HTTPS = <<~RUBY
    Net::HTTP.start("api.test", 443, use_ssl: true) do |http|
      http.get("/", { "Authorization" => "Bearer kobako-token" })
    end
  RUBY

  # @behavior OB-067
  def test_a_credentials_value_is_recorded_without_the_value
    mock = mock_resolving({ "api.test" => "93.184.216.34" })
    sandbox = mock_sandbox(mock) do |net|
      net.endpoint "api.test", port: 443
      net.credential(:bearer, placeholder: "kobako-token") { "s3cret" }
    end
    execution = sandbox.eval(format(RESCUED, script: BOUND_HTTPS))
    _, exit = span(execution.events, "network:credential")

    assert_equal [{ sent: true }, false], [exit&.payload, execution.events.inspect.include?("s3cret")],
                 "a bound HTTPS request whose credential answers a value must record a network:credential span " \
                 "closed with sent: true, and no event may carry the value"
  end
end
