# frozen_string_literal: true

require_relative "../registry"

# What the host pays for every invocation, read against a guest that ignores
# its input and answers nil, so the whole time is the host's: the Run
# envelope, the boundary crossing, decoding the outcome, and the Execution.
null_guest = File.expand_path("../../../test/fixtures/minimal_null_guest.wat", __dir__)
null = ->(rate) { Kobako::Sandbox.new(wasm_path: null_guest, sample_rate: rate) }

Kobako::Bench::V2.row(
  id: "host_invocation/eval", title: "An eval", unit: "time per invocation",
  sandbox: null, step: ->(sandbox) { sandbox.eval("nil") }
)

Kobako::Bench::V2.row(
  id: "host_invocation/run", title: "A run with no arguments", unit: "time per invocation",
  sandbox: null, step: ->(sandbox) { sandbox.run(:Noop) }
)

Kobako::Bench::V2.row(
  id: "host_invocation/run-arguments", title: "A run with an Integer and a keyword", unit: "time per invocation",
  sandbox: null, step: ->(sandbox) { sandbox.run(:Echo, 42, name: :alice) }
)

# Every invocation sends the guest each bound Service's path, even when the
# script calls none of them.
Kobako::Bench::V2.row(
  id: "host_invocation/bound-service-k8", title: "A bound Service the script never calls",
  unit: "time per Service",
  sandbox: lambda { |rate|
    null.call(rate).tap { |bound| 8.times { |i| bound.bind("Bench::S#{i}", -> {}) } }
  },
  step: ->(sandbox) { sandbox.eval("nil") }, minus: { sandbox: null }, per: 8
)
