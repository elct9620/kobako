# frozen_string_literal: true

require "test_helper"

# E2E — how a script's connects and requests fail when the network beneath
# them fails, stalls, or cannot say the host's addresses, staged through a
# Kobako::Network::Mock.
class TestE2ENetworkMockFailures < Minitest::Test
  include E2eGuestHelper
  include NetworkLoopback

  PUBLIC = "93.184.216.34"

  CONNECT = <<~RUBY
    begin
      TCPSocket.new("app.test", 80)
    rescue => e
      e.class.to_s
    end
  RUBY

  # Each errno a host socket's dial fails with, and the Errno the guest raises
  # for the wasi:sockets code it answers, read through wasi-libc's mapping:
  # unknown reads as EOPNOTSUPP, which Linux names ENOTSUP too,
  # remote-unreachable as EHOSTUNREACH, out-of-memory as ENOMEM, invalid-state
  # as ENOTCONN, and not-supported as ENOTSUP.
  HOST_FAILURES = {
    "EPIPE" => "Errno::ENOTSUP", "EADDRINUSE" => "Errno::EADDRINUSE", "ECONNRESET" => "Errno::ECONNRESET",
    "ENETDOWN" => "Errno::EHOSTUNREACH", "EHOSTDOWN" => "Errno::EHOSTUNREACH",
    "ENOBUFS" => "Errno::ENOMEM", "EDESTADDRREQ" => "Errno::ENOTCONN",
    "ENOPROTOOPT" => "Errno::ENOTSUP", "EINVAL" => "Errno::EINVAL"
  }.freeze

  # What the guest's connect to `app.test` raises when the host fails it
  # with the errno +name+.
  def raised_for(name)
    mock = mock_resolving({ "app.test" => PUBLIC })
    mock.refuse(PUBLIC, 80, Errno.const_get(name))
    mock_sandbox(mock) { |net| add_tcp_hosts(net, "app.test") }.eval(CONNECT).value
  end

  # @behavior NW-074
  def test_a_host_failure_answers_the_code_wasmtime_wasi_gives_it
    assert_equal HOST_FAILURES, HOST_FAILURES.keys.to_h { |name| [name, raised_for(name)] },
                 "a connect failing on the host with each errno must raise what its wasi:sockets code reads as, " \
                 "the code wasmtime-wasi gives that errno"
  end

  # Each errno a host socket's dial fails with under a request, and the Errno
  # the guest's Net::HTTP raises for the wasi:http code it answers.
  REQUEST_FAILURES = {
    "ECONNREFUSED" => "Errno::ECONNREFUSED", "EHOSTUNREACH" => "Errno::EHOSTUNREACH",
    "ENETUNREACH" => "Errno::EHOSTUNREACH", "ENETDOWN" => "Errno::EHOSTUNREACH",
    "EAFNOSUPPORT" => "Errno::EHOSTUNREACH", "EHOSTDOWN" => "Errno::ECONNREFUSED",
    "EADDRNOTAVAIL" => "Socket::ResolutionError"
  }.freeze

  # What the guest's request to `web.test` raises when the host fails its
  # dial with the errno +name+.
  def request_raised_for(name)
    mock = mock_resolving({ "web.test" => PUBLIC })
    mock.refuse(PUBLIC, 80, Errno.const_get(name))
    sandbox = mock_sandbox(mock) { |net| net.endpoint "web.test", port: 80 }
    sandbox.eval(format(HTTP_EACH, hosts: ["web.test"])).value.first
  end

  # @behavior NW-225
  def test_a_request_whose_dial_fails_answers_the_code_wasmtime_wasi_http_gives_it
    assert_equal REQUEST_FAILURES, REQUEST_FAILURES.keys.to_h { |name| [name, request_raised_for(name)] },
                 "a Net::HTTP request whose dial fails on the host with each errno must raise what its wasi:http " \
                 "code reads as, the code wasmtime-wasi-http gives that errno"
  end

  HTTP_EACH = <<~RUBY
    %<hosts>p.map do |host|
      Net::HTTP.get(host, "/")
    rescue => e
      e.class.to_s
    end
  RUBY

  # An entry recording each read of its endpoints, each name its resolve
  # hook is asked, and each host its connect hook judges into +calls+, its
  # connect hook refusing `refused.test`.
  def watched_entry(calls)
    entry = Object.new
    entry.define_singleton_method(:endpoints) do
      calls[:endpoints] << :read
      %w[refused.test ::1].map { |host| Kobako::Egress::Endpoint.new(host:, port: 80) }
    end
    entry.define_singleton_method(:resolve?) { |name| calls[:resolve?] << name }
    entry.define_singleton_method(:connect?) do |connection|
      (calls[:connect?] << connection.host).last != "refused.test"
    end
    entry
  end

  # @behavior NW-077
  def test_a_request_is_judged_once_in_order_and_never_over_ipv6
    mock = mock_resolving({ "refused.test" => PUBLIC })
    calls = { endpoints: [], resolve?: [], connect?: [] }
    sandbox = Kobako::Sandbox.new(wasm_path: E2eGuestHelper::REAL_WASM, network: mock)
                             .egress(:watched, watched_entry(calls))
    value = sandbox.eval(format(HTTP_EACH, hosts: %w[refused.test [::1]])).value

    expected_calls = { endpoints: [:read], resolve?: [], connect?: ["refused.test", "::1"] }

    assert_equal [%w[Errno::EACCES Errno::EACCES], expected_calls, []], [value, calls, mock.lookups],
                 "a request a connect hook refuses must ask no resolve hook and no resolver, an IPv6 authority an " \
                 "endpoint names must meet the connect hook and then be refused, and the endpoints must be read once"
  end

  # @behavior NW-154
  def test_a_connect_or_a_request_is_refused_when_the_hosts_own_addresses_cannot_be_read
    mock = mock_resolving({ "app.test" => PUBLIC, "web.test" => PUBLIC }, interface_addrs: nil)
    sandbox = mock_sandbox(mock) do |net|
      add_tcp_hosts(net, "app.test")
      net.endpoint "web.test", port: 80
    end
    answers = [sandbox.eval(CONNECT).value, sandbox.eval(format(HTTP_EACH, hosts: ["web.test"])).value]

    assert_equal ["Errno::EACCES", ["Errno::EACCES"], []], [*answers, mock.dialed_addresses],
                 "with a network that cannot say the host's own addresses, a connect to a name and an HTTP request " \
                 "to one must each be refused, dialing nothing"
  end
end
