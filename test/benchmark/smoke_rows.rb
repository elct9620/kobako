# frozen_string_literal: true

require_relative "../../benchmark/registry"

# Small rows the framework tests run, in the shared worker and alone, so a
# session's whole path is exercised without the real rows.
Kobako::Bench.row(
  id: "smoke/eval", title: "One eval", unit: "time per step", iterations: 20,
  step: ->(sandbox) { sandbox.eval("1 + 1") },
  # The reference sleeps past the clock's microsecond, so its time reads
  # above zero however few calls the sample takes.
  references: { CRuby: { title: "CRuby, a pause", work: -> { sleep(0.00001) } } }
)

Kobako::Bench.row(
  id: "smoke/timed-only", title: "One eval, timed only", unit: "time per step", iterations: 20,
  instructions: false, step: ->(sandbox) { sandbox.eval("1 + 1") }
)

Kobako::Bench.row(
  id: "smoke/first-sandbox", title: "First Sandbox", unit: "time to the first step",
  worker: :alone, cache: :empty, instructions: false,
  step: ->(sandbox) { sandbox.eval("1 + 1") }
)

# A row measured against its minus step: what four sums add to an empty
# run, per sum.
Kobako::Bench.row(
  id: "smoke/paired", title: "One sum", unit: "time per sum", iterations: 20, per: 4,
  step: ->(sandbox) { sandbox.eval("1 + 1; 1 + 1; 1 + 1; 1 + 1") },
  minus: { step: ->(sandbox) { sandbox.eval("nil") } }
)

# A row whose step reports its own values: the number of steps its
# Sandbox has run, read at its largest, and a constant size read at its
# median. The count is the Sandbox's own, so a measurement reads the same
# however many ran before it in the process.
steps = Hash.new(0).compare_by_identity
Kobako::Bench.row(
  id: "smoke/reported", title: "Reported values", unit: "per step", iterations: 5,
  quantities: { count: { reading: :max, unit: :seconds }, size: { reading: :median, unit: :bytes } },
  step: lambda { |sandbox|
    sandbox.eval("1 + 1")
    { count: steps[sandbox] += 1, size: 1024 }
  },
  references: { plain: { title: "Plain Ruby", work: -> { { count: 1, size: 2048 } } } }
)

# A row whose step never returns, as a hung row would.
Kobako::Bench.row(
  id: "smoke/hung", title: "A hung step", unit: "time per step", iterations: 1,
  step: ->(_sandbox) { sleep }
)
