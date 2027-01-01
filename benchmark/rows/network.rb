# frozen_string_literal: true

require_relative "../loopback"
require_relative "../registry"
require_relative "../workloads"

# The network rows: each sends one kind of traffic through an egress entry
# to a stand-in server on the loopback address, and reads what the traffic
# adds to a Code Mode step against the same run without it. A run makes at
# most 50 connections, so a row repeats its part K times within them, and
# K is in its id. Each row dials the loopback address itself, and the one
# that looks a name up resolves it from a Mock, so no row reaches past this
# machine.
workloads = Kobako::Bench::Workloads
loopback = Kobako::Bench::Loopback
code_mode = ->(script) { ->(sandbox) { workloads.code_mode_eval(sandbox, script) } }
empty = { step: code_mode.call("nil") }
dial = ->(server) { "#{server.address.inspect}, #{server.port}" }

# A Code Mode Sandbox whose egress entry reaches the shared server of
# +kind+ over +protocol+, the block, when given, adding the endpoint's
# rules; +options+ are the Sandbox's others, such as +memory_limit+.
egress_sandbox = lambda do |kind, protocol, **options, &rules|
  lambda do |rate|
    server = loopback.instance(kind)
    workloads.code_mode_sandbox(rate, **options).egress(:loopback) do |net|
      net.endpoint(server.address, port: server.port, protocol:, addresses: [:local], &rules)
    end
  end
end

# Bytes sent and read back whole over one TCP connection, a message at a
# time, at the sizes a small reply, a page, and a large file take, the
# largest just under the 1 MiB a String may hold. The largest sent and
# read back whole outgrows the default memory limit, so it runs under four
# times as much. What a transfer retires while it waits for the echo
# follows the scheduler, so none is counted.
{ "1kib" => [1024, "1 KiB", 20, {}], "64kib" => [64 * 1024, "64 KiB", 20, {}],
  "1mib-less-1kib" => [(1024 * 1024) - 1024, "1 MiB less 1 KiB", 4, { memory_limit: 16 * 1024 * 1024 }] }
  .each do |size, (bytes, label, repeats, options)|
  transfer = lambda { |times|
    server = loopback.instance(:echo)
    code_mode.call("socket = TCPSocket.new(#{dial.call(server)}); socket.write(\"#{bytes}\\n\"); " \
                   "message = \"x\" * #{bytes}; " \
                   "#{times}.times { socket.write(message); socket.read(#{bytes}) }; socket.close")
  }
  Kobako::Bench.row(
    id: "micro/tcp-echo-#{size}-k#{repeats}", title: "#{label} sent and read back over TCP",
    unit: "time per transfer", instructions: false,
    sandbox: egress_sandbox.call(:echo, :tcp, **options),
    step: ->(sandbox) { transfer.call(repeats).call(sandbox) },
    minus: { step: ->(sandbox) { transfer.call(0).call(sandbox) } },
    per: repeats
  )
end

# An HTTP GET answered with a small body, each on a connection of its own.
get = ->(server) { "20.times { Net::HTTP.new(#{dial.call(server)}).get(\"/items/1\").body }" }
Kobako::Bench.row(
  id: "micro/http-get-k20", title: "An HTTP GET of a small body", unit: "time per request",
  sandbox: egress_sandbox.call(:http, :http),
  step: ->(sandbox) { workloads.code_mode_eval(sandbox, get.call(loopback.instance(:http))) }, minus: empty, per: 20
)

# The same GET judged by an endpoint's allow rules, the one it matches
# last, as a host lists the paths an API offers.
[1, 10, 100].each do |count|
  Kobako::Bench.row(
    id: "micro/http-rules-#{count}-k20", title: "An HTTP GET past #{count} allow #{count == 1 ? "rule" : "rules"}",
    unit: "time per request",
    sandbox: egress_sandbox.call(:http, :http) do |rules|
      (count - 1).times { |i| rules.allow("GET", "/other-#{i}/**") }
      rules.allow("GET", "/items/*")
    end,
    step: ->(sandbox) { workloads.code_mode_eval(sandbox, get.call(loopback.instance(:http))) }, minus: empty, per: 20
  )
end

# A datagram sent and its echo read on one connected UDP socket, which
# waits for the echo as a TCP transfer does, so it is not counted either.
udp = ->(server) { "socket = UDPSocket.new; socket.connect(#{dial.call(server)})" }
Kobako::Bench.row(
  id: "micro/udp-echo-k20", title: "A UDP datagram sent and its echo read", unit: "time per exchange",
  instructions: false,
  sandbox: egress_sandbox.call(:udp, :udp),
  step: lambda { |sandbox|
    workloads.code_mode_eval(sandbox, "#{udp.call(loopback.instance(:udp))}; " \
                                      "20.times { socket.send(\"ping\", 0); socket.recv(16) }; socket.close")
  },
  minus: { step: lambda { |sandbox|
    workloads.code_mode_eval(sandbox, "#{udp.call(loopback.instance(:udp))}; socket.close")
  } },
  per: 20
)

# A lookup of a name an endpoint names, answered from a Mock's table.
Kobako::Bench.row(
  id: "micro/lookup-k40", title: "A name lookup", unit: "time per lookup",
  sandbox: lambda { |rate|
    mock = Kobako::Network::Mock.new.tap { |table| table.resolve("bench.test", to: "93.184.216.34") }
    workloads.code_mode_sandbox(rate, network: mock).egress(:named) do |net|
      net.endpoint("bench.test", port: 80, protocol: :tcp)
    end
  },
  step: code_mode.call('40.times { Addrinfo.getaddrinfo("bench.test", 80) }'), minus: empty, per: 40
)
