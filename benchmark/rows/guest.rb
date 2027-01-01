# frozen_string_literal: true

require_relative "../registry"
require_relative "../features"
require_relative "../guest"
require_relative "../workloads"

# The guest rows: each grows one thing a script or its host can grow, the
# Handles a run holds, the yields of a call, the depth of a result, a
# script's length, the Services bound, the snippets preloaded, and the
# output written, so a cost growing with it shows from release to release.
# A row repeating a part K times is read against the same run without it,
# and K is in its id.
workloads = Kobako::Bench::Workloads
features = Kobako::Bench::Features
guest = Kobako::Bench::Guest
code_mode = ->(script) { ->(sandbox) { workloads.code_mode_eval(sandbox, script) } }
empty = { step: code_mode.call("nil") }

# A call on a Handle while the run holds many: the Handles come in as the
# entry point's arguments, and each row calls as often as it holds, so the
# calls outweigh the spread of passing them all in.
{ 1_000 => 100, 10_000 => 20 }.each do |count, iterations|
  users = nil
  handles = -> { users ||= guest.users(count) }
  Kobako::Bench.row(
    id: "micro/handle-call-held-#{count}-k#{count}", title: "A call on a Handle, #{count} Handles held",
    unit: "time per call", iterations:, sandbox: guest.method(:handle_sandbox),
    step: ->(sandbox) { sandbox.run(:Call, count, *handles.call) },
    minus: { step: ->(sandbox) { sandbox.run(:Hold, *handles.call) } }, per: count
  )
end

# A call on a Handle answering another Handle, then a call on that one, as
# a script goes from one record to the next.
Kobako::Bench.row(
  id: "micro/handle-chain-k20", title: "A call on a Handle another Handle call answered", unit: "time per chain",
  sandbox: ->(rate) { workloads.code_mode_sandbox(rate).bind("Org::Teams", guest::Teams.new) },
  step: code_mode.call('team = Org::Teams.find("core"); 20.times { team.lead.name }'),
  minus: { step: code_mode.call('Org::Teams.find("core")') }, per: 20
)

# One Service call yielding many times into the guest's block, and a yield
# whose block leaves the call: by a break, by a break out of a second call
# the first one's block made, and by an exception the script rescues.
Kobako::Bench.row(
  id: "micro/service-yield-k1000", title: "A Service yielding 1000 times in one call", unit: "time per yield",
  sandbox: lambda { |rate|
    workloads.code_mode_sandbox(rate, store: workloads::KvStore.new.tap { |kv| 1000.times { |i| kv.set("k#{i}", i) } })
  },
  step: code_mode.call("KV::Store.each_key(1000) { |key| key }"),
  minus: { step: code_mode.call("KV::Store.each_key(0) { |key| key }") }, per: 1000
)

Kobako::Bench.row(
  id: "micro/service-yield-break-k20", title: "A Service yielding to a block that breaks", unit: "time per break",
  sandbox: ->(rate) { workloads.code_mode_sandbox(rate, store: workloads::KvStore.new.tap { |kv| kv.set("k", 1) }) },
  step: code_mode.call("20.times { KV::Store.each_key(1) { |key| break key } }"),
  minus: { step: code_mode.call("20.times { KV::Store.each_key(0) { |key| key } }") }, per: 20
)

Kobako::Bench.row(
  id: "micro/service-yield-nested-break-k20", title: "A Service yielding to a block that calls and breaks",
  unit: "time per break",
  sandbox: ->(rate) { workloads.code_mode_sandbox(rate, store: workloads::KvStore.new.tap { |kv| kv.set("k", 1) }) },
  step: code_mode.call("20.times { KV::Store.each_key(1) { KV::Store.each_key(1) { |key| break key } } }"),
  minus: { step: code_mode.call("20.times { KV::Store.each_key(1) { KV::Store.each_key(0) { |key| key } } }") },
  per: 20
)

Kobako::Bench.row(
  id: "micro/service-yield-raise-k20", title: "A Service yielding to a block that raises", unit: "time per exception",
  sandbox: ->(rate) { workloads.code_mode_sandbox(rate, store: workloads::KvStore.new.tap { |kv| kv.set("k", 1) }) },
  step: code_mode.call('20.times { begin; KV::Store.each_key(1) { raise "x" }; rescue => e; e; end }'),
  minus: { step: code_mode.call("20.times { begin; KV::Store.each_key(0) { |key| key }; rescue => e; e; end }") },
  per: 20
)

# A result nested in Arrays, each read against the same 1 KiB String
# answered bare, so what a level of nesting adds shows apart from the
# String inside.
[1, 64].each do |depth|
  Kobako::Bench.row(
    id: "micro/result-depth-#{depth}", title: "A 1 KiB String #{depth} Arrays deep as the result",
    unit: "time per level", sandbox: workloads.method(:code_mode_sandbox),
    step: code_mode.call(guest.nested_array(depth)),
    minus: { step: code_mode.call(guest.nested_array(0)) }, per: depth
  )
end

# A script's length: one statement as the floor every step pays, and longer
# scripts read against it, so each shows what its length adds to a step.
one_statement = code_mode.call(guest.statements(1))
Kobako::Bench.row(
  id: "micro/script-1", title: "A script of 1 statement", unit: "time per step",
  sandbox: workloads.method(:code_mode_sandbox), step: one_statement
)

[20, 100, 400].each do |count|
  Kobako::Bench.row(
    id: "micro/script-#{count}", title: "A script of #{count} statements", unit: "time added to a step",
    sandbox: workloads.method(:code_mode_sandbox), step: code_mode.call(guest.statements(count)),
    minus: { step: one_statement }
  )
end

# Services bound on a Sandbox, each run setting them all up for the guest:
# 32 at the top level, in one namespace, and in a namespace each, read
# against a Sandbox binding none.
{ "top-level" => ["32 Services bound at the top level", ->(i) { "Tool#{i}" }],
  "one-namespace" => ["32 Services bound in one namespace", ->(i) { "Tools::Tool#{i}" }],
  "namespace-each" => ["32 Services bound in a namespace each", ->(i) { "Tool#{i}::Client" }] }
  .each do |shape, (title, path)|
  Kobako::Bench.row(
    id: "micro/bindings-32-#{shape}", title:, unit: "time added to a step",
    sandbox: ->(rate) { guest.bound_sandbox(rate, Array.new(32, &path)) },
    step: ->(sandbox) { sandbox.eval("nil") },
    minus: { sandbox: ->(rate) { guest.bound_sandbox(rate, []) } }
  )
end

# Fewer preloaded snippets than features/preload-k64, read the same way, so
# the two show whether a snippet's cost holds as their number grows.
Kobako::Bench.row(
  id: "features/preload-k8", title: "A preloaded snippet, 8 preloaded", unit: "time per snippet per step",
  sandbox: ->(rate) { features.snippet_sandbox(rate, 8) }, step: ->(sandbox) { sandbox.run(:Noop) },
  minus: { sandbox: ->(rate) { features.snippet_sandbox(rate, 0) } }, per: 8
)

# Writing a line to stderr, captured as stdout is.
Kobako::Bench.row(
  id: "features/stderr-k100", title: "Writing a line to stderr", unit: "time per line",
  sandbox: workloads.method(:code_mode_sandbox),
  step: code_mode.call("100.times { $stderr.puts #{features::LINE.inspect} }"), minus: empty, per: 100
)
