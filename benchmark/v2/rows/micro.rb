# frozen_string_literal: true

require "fileutils"
require "msgpack"
require "socket"
require "tmpdir"

require_relative "../loopback"
require_relative "../registry"
require_relative "../sessions"
require_relative "../workloads"

# The micro rows: each varies one part of a Code Mode step, on the same
# Sandbox and under the same grants, so how many times its reference it
# costs shows where kobako is weak. A row repeating a part K times is set
# against the same run without it, and K is in its id.
workloads = Kobako::Bench::V2::Workloads
code_mode = ->(script) { ->(sandbox) { workloads.code_mode_eval(sandbox, script) } }
empty = { step: code_mode.call("nil") }

# A Service call, and a Service yielding into the guest's block.
store = workloads::KvStore.new.tap { |kv| kv.set("k", 1) }
Kobako::Bench::V2.row(
  id: "micro/service-call-k20", title: "A Service call", unit: "time per call",
  sandbox: workloads.method(:code_mode_sandbox), step: code_mode.call('20.times { KV::Store.get("k") }'),
  minus: empty, per: 20,
  references: { method: { title: "A Ruby method call", work: -> { store.get("k") } } }
)

keyed = workloads::KvStore.new.tap { |kv| 20.times { |i| kv.set("k#{i}", i) } }
yielder = Object.new
def yielder.call = yield("k")
Kobako::Bench::V2.row(
  id: "micro/service-yield-k20", title: "A Service yielding to the guest's block", unit: "time per yield",
  sandbox: ->(rate) { workloads.code_mode_sandbox(rate, store: keyed) },
  step: code_mode.call("KV::Store.each_key(20) { |key| key }"),
  minus: { step: code_mode.call("KV::Store.each_key(0) { |key| key }") }, per: 20,
  references: { yield: { title: "A Ruby method yielding to a block", work: -> { yielder.call { |key| key } } } }
)

# A result crossing back, up to just under the 1 MiB a String may hold.
{ "1kib" => [1024, "1 KiB"], "32kib" => [32 * 1024, "32 KiB"],
  "1mib-less-1kib" => [(1024 * 1024) - 1024, "1 MiB less 1 KiB"] }.each do |size, (bytes, shown)|
  text = "x" * bytes
  Kobako::Bench::V2.row(
    id: "micro/result-#{size}", title: "A #{shown} String as the result", unit: "time per step",
    sandbox: workloads.method(:code_mode_sandbox), step: code_mode.call("\"x\" * #{bytes}"),
    references: { msgpack: { title: "The same String packed and unpacked by MessagePack",
                             work: -> { MessagePack.unpack(MessagePack.pack(text)) } } }
  )
end

# Grants given to one invocation: a writable workspace and the API. They
# add to a step once, so a thousand pairs settle what a hundred cannot.
without_grants = ->(sandbox) { sandbox.eval(workloads::CODE_MODE_STEP) }
ungranted = nil
Kobako::Bench::V2.row(
  id: "micro/grants", title: "Granting an invocation a mount and a network", unit: "time per step", iterations: 1000,
  sandbox: workloads.method(:code_mode_sandbox), step: workloads.method(:code_mode_step),
  minus: { step: without_grants },
  references: { none: { title: "The same step granted nothing", work: lambda {
    without_grants.call(ungranted ||= workloads.code_mode_sandbox(0))
  } } }
)

# Reading a file through a mount, again and again: after the first read
# the path is warm.
page = nil
written = lambda {
  page ||= File.join(Dir.mktmpdir("kobako-bench-mount").tap { |dir| at_exit { FileUtils.remove_entry(dir) } },
                     "page.txt").tap { |path| File.write(path, workloads::WebFetch::PAGE) }
}
Kobako::Bench::V2.row(
  id: "micro/file-read-k20", title: "Reading a mounted 4 KiB file again", unit: "time per read",
  sandbox: lambda { |rate|
    workloads.code_mode_sandbox(rate).mount("/data", Kobako::Filesystem::Bind.new(File.dirname(written.call)))
  },
  step: code_mode.call('20.times { File.read("/data/page.txt") }'), minus: empty, per: 20,
  references: { file: { title: "`File.read` of the same file on the host", work: -> { File.read(written.call) } } }
)

# Connecting to a stand-in server on the loopback address through a
# network entry, at most 50 connections in a run.
loopback = Kobako::Bench::V2::Loopback
connect = lambda { |server|
  "40.times { socket = TCPSocket.new(#{server.address.inspect}, #{server.port}); socket.read; socket.close }"
}
Kobako::Bench::V2.row(
  id: "micro/connect-k40", title: "A TCP connection through a network entry", unit: "time per connection",
  sandbox: lambda { |rate|
    server = loopback.shared
    workloads.code_mode_sandbox(rate).network(:loopback) do |net|
      net.endpoint(server.address, port: server.port, protocol: :tcp, addresses: [:local])
    end
  },
  step: ->(sandbox) { workloads.code_mode_eval(sandbox, connect.call(loopback.shared)) }, minus: empty, per: 40,
  references: { socket: { title: "`Socket.tcp` to the same server, read and closed", work: lambda {
    server = loopback.shared
    Socket.tcp(server.address, server.port).then { |socket| socket.read && socket.close }
  } } }
)

# Recording every run, the events a subscriber reads included. It adds
# about 1% to a step, under the spread between worker starts, so the row
# shows its size and is too unsteady to gate.
unrecorded = nil
Kobako::Bench::V2.row(
  id: "micro/recording", title: "Recording a Code Mode step", unit: "time per step", iterations: 1000,
  sandbox: ->(_rate) { workloads.code_mode_sandbox(1) }, step: workloads.method(:code_mode_step),
  minus: { sandbox: ->(_rate) { workloads.code_mode_sandbox(0) } },
  references: { unrecorded: { title: "The same step with `sample_rate: 0`", work: lambda {
    workloads.code_mode_step(unrecorded ||= workloads.code_mode_sandbox(0))
  } } }
)

# The mruby VM itself, against CRuby running the same script.
{ "loop" => Kobako::Bench::V2::Sessions::COMPUTE, "strings" => workloads::STRINGS }.each do |work, script|
  Kobako::Bench::V2.row(
    id: "micro/vm-#{work}", title: "A #{work}-bound script", unit: "time per step",
    sandbox: workloads.method(:code_mode_sandbox), step: code_mode.call(script),
    references: { cruby: { title: "CRuby running the same script", work: -> { workloads.in_cruby(script, {}) } } }
  )
end
