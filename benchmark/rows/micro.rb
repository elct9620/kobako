# frozen_string_literal: true

require "fileutils"
require "tmpdir"

require_relative "../loopback"
require_relative "../registry"
require_relative "../sessions"
require_relative "../workloads"

# The micro rows: each varies one part of a Code Mode step, on the same
# Sandbox and under the same grants, so each part's cost can be followed
# from release to release. A row repeating a part K times is read against
# the same run without it, and K is in its id.
workloads = Kobako::Bench::Workloads
code_mode = ->(script) { ->(sandbox) { workloads.code_mode_eval(sandbox, script) } }
empty = { step: code_mode.call("nil") }

# A Service call, and a Service yielding into the guest's block.
Kobako::Bench.row(
  id: "micro/service-call-k20", title: "A Service call", unit: "time per call",
  sandbox: ->(rate) { workloads.code_mode_sandbox(rate, store: workloads::KvStore.new.tap { |kv| kv.set("k", 1) }) },
  step: code_mode.call('20.times { KV::Store.get("k") }'), minus: empty, per: 20
)

Kobako::Bench.row(
  id: "micro/service-yield-k20", title: "A Service yielding to the guest's block", unit: "time per yield",
  sandbox: lambda { |rate|
    workloads.code_mode_sandbox(rate, store: workloads::KvStore.new.tap { |kv| 20.times { |i| kv.set("k#{i}", i) } })
  },
  step: code_mode.call("KV::Store.each_key(20) { |key| key }"),
  minus: { step: code_mode.call("KV::Store.each_key(0) { |key| key }") }, per: 20
)

# A call on a Handle: a host object a Service answered, which the guest
# holds by reference and calls through.
Kobako::Bench.row(
  id: "micro/handle-call-k20", title: "A call on a Handle", unit: "time per call",
  sandbox: ->(rate) { workloads.code_mode_sandbox(rate).bind("Repo::Users", workloads::Users.new) },
  step: code_mode.call('user = Repo::Users.find("ada"); 20.times { user.name }'),
  minus: { step: code_mode.call('Repo::Users.find("ada")') }, per: 20
)

# A payload crossing the boundary, from 64 B up to just under the 1 MiB a
# String may hold: a result coming back, and an argument going in to a
# preloaded entry point, each less the same step with an empty String.
sizes = { "64b" => [64, "64 B"], "1kib" => [1024, "1 KiB"], "64kib" => [64 * 1024, "64 KiB"],
          "1mib-less-1kib" => [(1024 * 1024) - 1024, "1 MiB less 1 KiB"] }
sizes.each do |size, (bytes, label)|
  Kobako::Bench.row(
    id: "micro/result-#{size}", title: "A #{label} String as the result", unit: "time added to a step",
    sandbox: workloads.method(:code_mode_sandbox), step: code_mode.call("\"x\" * #{bytes}"),
    minus: { step: code_mode.call('""') }
  )
  payload = "x" * bytes
  Kobako::Bench.row(
    id: "micro/argument-#{size}", title: "A #{label} String as the argument", unit: "time added to a step",
    sandbox: lambda { |rate|
      Kobako::Sandbox.new(sample_rate: rate).preload(code: "Size = ->(text) { text.bytesize }", name: :Size)
    },
    step: ->(sandbox) { sandbox.run(:Size, payload) }, minus: { step: ->(sandbox) { sandbox.run(:Size, "") } }
  )
end

# An Array of 1000 elements of one type crossing the boundary, as the guest
# writes one element and as the host holds the Array: a result less the same
# step keeping the Array to itself, and an argument less an empty Array.
elements = { "integers" => ["Integers", "i", (0...1000).to_a],
             "strings" => ["8 B Strings", '"abcdefgh"', ["abcdefgh"] * 1000],
             "symbols" => ["Symbols", ":abcdefgh", [:abcdefgh] * 1000] }
elements.each do |element, (label, literal, array)|
  setup = "list = Array.new(1000) { |i| #{literal} }"
  Kobako::Bench.row(
    id: "micro/result-#{element}-1000", title: "An Array of 1000 #{label} as the result", unit: "time added to a step",
    sandbox: workloads.method(:code_mode_sandbox), step: code_mode.call("#{setup}; list"),
    minus: { step: code_mode.call("#{setup}; nil") }
  )
  Kobako::Bench.row(
    id: "micro/argument-#{element}-1000", title: "An Array of 1000 #{label} as the argument",
    unit: "time added to a step",
    sandbox: lambda { |rate|
      Kobako::Sandbox.new(sample_rate: rate).preload(code: "Size = ->(list) { list.size }", name: :Size)
    },
    step: ->(sandbox) { sandbox.run(:Size, array) }, minus: { step: ->(sandbox) { sandbox.run(:Size, []) } }
  )
end

Kobako::Bench.row(
  id: "micro/result-hash-1000", title: "A Hash of 1000 entries as the result", unit: "time per step",
  sandbox: workloads.method(:code_mode_sandbox), step: code_mode.call(workloads::RECORDS)
)

# Grants given to one invocation, and recording every run, the events a
# subscriber reads included. Each adds once to a step, about 2% and 1% of
# it, near the spread between worker starts, so a thousand pairs a start
# show their size and a session gates them only when they hold steady.
Kobako::Bench.row(
  id: "micro/grants", title: "Granting an invocation a mount and an egress entry", unit: "time added to a step",
  iterations: 1000,
  sandbox: workloads.method(:code_mode_sandbox), step: workloads.method(:code_mode_step),
  minus: { step: ->(sandbox) { sandbox.eval(workloads::CODE_MODE_STEP) } }
)

# Reading a file through a mount, again and again: after the first read
# the path is warm.
page = nil
page_path = lambda {
  page ||= File.join(Dir.mktmpdir("kobako-bench-mount").tap { |dir| at_exit { FileUtils.remove_entry(dir) } },
                     "page.txt").tap { |path| File.write(path, workloads::WebFetch::PAGE) }
}
Kobako::Bench.row(
  id: "micro/file-read-k20", title: "Reading a mounted 4 KiB file again", unit: "time per read",
  sandbox: lambda { |rate|
    workloads.code_mode_sandbox(rate).mount("/data", Kobako::Filesystem::Bind.new(File.dirname(page_path.call)))
  },
  step: code_mode.call('20.times { File.read("/data/page.txt") }'), minus: empty, per: 20
)

# The same reads through a mount whose policy block judges each open.
Kobako::Bench.row(
  id: "micro/file-read-policy-k20", title: "Reading a mounted 4 KiB file its policy allows", unit: "time per read",
  sandbox: lambda { |rate|
    workloads.code_mode_sandbox(rate).mount("/data", Kobako::Filesystem::Bind.new(File.dirname(page_path.call))) do
      |path, _access| path.start_with?("/data/")
    end
  },
  step: code_mode.call('20.times { File.read("/data/page.txt") }'), minus: empty, per: 20
)

# Connecting to a stand-in server on the loopback address through an
# egress entry, at most 50 connections in a run.
loopback = Kobako::Bench::Loopback
connect = lambda { |server|
  "40.times { socket = TCPSocket.new(#{server.address.inspect}, #{server.port}); socket.read; socket.close }"
}
Kobako::Bench.row(
  id: "micro/connect-k40", title: "A TCP connection through an egress entry", unit: "time per connection",
  sandbox: lambda { |rate|
    server = loopback.instance
    workloads.code_mode_sandbox(rate).egress(:loopback) do |net|
      net.endpoint(server.address, port: server.port, protocol: :tcp, addresses: [:local])
    end
  },
  step: ->(sandbox) { workloads.code_mode_eval(sandbox, connect.call(loopback.instance)) }, minus: empty, per: 40
)

Kobako::Bench.row(
  id: "micro/recording", title: "Recording a Code Mode step", unit: "time added to a step", iterations: 1000,
  sandbox: ->(_rate) { workloads.code_mode_sandbox(1) }, step: workloads.method(:code_mode_step),
  minus: { sandbox: ->(_rate) { workloads.code_mode_sandbox(0) } }
)

# The mruby VM itself, against CRuby running the same script: each less an
# empty step, so neither carries what a step costs around its script.
{ "loop" => Kobako::Bench::Sessions::COMPUTE, "string" => workloads::STRINGS }.each do |work, script|
  Kobako::Bench.row(
    id: "micro/vm-#{work}", title: "A #{work}-bound script", unit: "time per step",
    sandbox: workloads.method(:code_mode_sandbox), step: code_mode.call(script), minus: empty,
    references: { CRuby: workloads.cruby(script, "CRuby running the same script, less an empty one") }
  )
end
