# frozen_string_literal: true

require_relative "../../benchmark/v2/registry"

# Two small rows the framework tests run, one in the shared worker and one
# alone, so a session's whole path is exercised without the real rows.
Kobako::Bench::V2.row(
  id: "smoke/eval", title: "One eval", unit: "time per step", iterations: 20,
  step: ->(sandbox) { sandbox.eval("1 + 1") }, references: { cruby: -> { 1 + 1 } }
)

Kobako::Bench::V2.row(
  id: "smoke/first-sandbox", title: "First Sandbox", unit: "time to the first step",
  worker: :alone, cache: :empty, instructions: false,
  step: ->(sandbox) { sandbox.eval("1 + 1") }
)
