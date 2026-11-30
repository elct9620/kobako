# frozen_string_literal: true

require_relative "../../benchmark/v2/registry"

# Small rows the framework tests run, in the shared worker and alone, so a
# session's whole path is exercised without the real rows.
Kobako::Bench::V2.row(
  id: "smoke/eval", title: "One eval", unit: "time per step", iterations: 20,
  step: ->(sandbox) { sandbox.eval("1 + 1") },
  references: { cruby: { title: "CRuby, the same sum", work: -> { 1 + 1 } } }
)

Kobako::Bench::V2.row(
  id: "smoke/timed-only", title: "One eval, timed only", unit: "time per step", iterations: 20,
  instructions: false, step: ->(sandbox) { sandbox.eval("1 + 1") }
)

Kobako::Bench::V2.row(
  id: "smoke/first-sandbox", title: "First Sandbox", unit: "time to the first step",
  worker: :alone, cache: :empty, instructions: false,
  step: ->(sandbox) { sandbox.eval("1 + 1") }
)

# A row measured against its minus step: what four sums add to an empty
# run, per sum.
Kobako::Bench::V2.row(
  id: "smoke/paired", title: "One sum", unit: "time per sum", iterations: 20, per: 4,
  step: ->(sandbox) { sandbox.eval("1 + 1; 1 + 1; 1 + 1; 1 + 1") },
  minus: { step: ->(sandbox) { sandbox.eval("nil") } }
)

# A row whose step reports its own values: a step number that grows with
# each call, read at its largest, and a constant size read at its median.
steps = 0
Kobako::Bench::V2.row(
  id: "smoke/reported", title: "Reported values", unit: "per step", iterations: 5,
  quantities: { count: { reading: :max, unit: :seconds }, size: { reading: :median, unit: :bytes } },
  step: lambda { |sandbox|
    sandbox.eval("1 + 1")
    { count: steps += 1, size: 1024 }
  },
  references: { plain: { title: "Plain Ruby", work: -> { { count: 1, size: 2048 } } } }
)
