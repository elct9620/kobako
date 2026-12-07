# frozen_string_literal: true

require "stringio"

require_relative "../registry"
require_relative "../features"
require_relative "../workloads"

# The feature rows: what each part of kobako's public surface a script or a
# host reaches for costs, set against the same work in CRuby where there
# is one. A row repeating its work K times is read against the same run
# without it, and K is in its id.
workloads = Kobako::Bench::Workloads
features = Kobako::Bench::Features
code_mode = ->(script) { ->(sandbox) { workloads.code_mode_eval(sandbox, script) } }
empty = { step: code_mode.call("nil") }

# A preloaded entry point, run with an argument.
Kobako::Bench.row(
  id: "features/run", title: "Running a preloaded entry point", unit: "time per step",
  sandbox: ->(rate) { features.counting_sandbox(rate) },
  step: ->(sandbox) { sandbox.run(:Count, workloads::WebFetch::PAGE) }
)

# Every preloaded snippet replays into each invocation.
Kobako::Bench.row(
  id: "features/preload-k64", title: "A preloaded snippet", unit: "time per snippet per step",
  sandbox: ->(rate) { features.snippet_sandbox(rate, 64) }, step: ->(sandbox) { sandbox.run(:Noop) },
  minus: { sandbox: ->(rate) { features.snippet_sandbox(rate, 0) } }, per: 64
)

# Writing a line to stdout, captured for the host.
Kobako::Bench.row(
  id: "features/stdout-k100", title: "Writing a line to stdout", unit: "time per line",
  sandbox: workloads.method(:code_mode_sandbox), step: code_mode.call(features::PUTS), minus: empty, per: 100,
  references: { StringIO: workloads.cruby(features::PUTS, "CRuby running the same script, its stdout a StringIO",
                                          stdout: true) }
)

# An exception raised and rescued inside the script, and one left for the
# host to rescue.
Kobako::Bench.row(
  id: "features/raise-rescue-k20", title: "Raising and rescuing an exception", unit: "time per exception",
  sandbox: workloads.method(:code_mode_sandbox), step: code_mode.call(features::RESCUE), minus: empty, per: 20,
  references: { CRuby: workloads.cruby(features::RESCUE, "CRuby running the same script, less an empty one") }
)

Kobako::Bench.row(
  id: "features/failed-step", title: "A step failing with an error the host rescues", unit: "time per step",
  sandbox: workloads.method(:code_mode_sandbox), step: features.method(:failing_step)
)

# Regexp and JSON, from the full variant Guest Binary.
full = { "regexp-k20" => ["Matching a Regexp", "time per match", features::MATCH],
         "json-generate-k20" => ["Generating JSON", "time per document", features::GENERATE],
         "json-parse-k20" => ["Parsing JSON", "time per document", features::PARSE] }
full.each do |name, (title, unit, script)|
  Kobako::Bench.row(
    id: "features/#{name}", title: title, unit: unit,
    sandbox: ->(rate) { features.full_sandbox(rate) }, step: ->(sandbox) { sandbox.eval(script) },
    minus: { step: ->(sandbox) { sandbox.eval("nil") } }, per: 20,
    references: { CRuby: workloads.cruby(script, "CRuby running the same script, less an empty one") }
  )
end
