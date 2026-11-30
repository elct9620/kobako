# frozen_string_literal: true

require_relative "../registry"
require_relative "../workloads"

# The headline rows: each answers one question an agent framework's author
# asks before choosing a sandbox.
workloads = Kobako::Bench::V2::Workloads

Kobako::Bench::V2.row(
  id: "headline/h1-code-mode-step", title: "One Code Mode step", unit: "time per step",
  sandbox: workloads.method(:code_mode_sandbox), step: workloads.method(:code_mode_step),
  references: {
    cruby: { title: "CRuby running the same script, no isolation", work: workloads.method(:code_mode_in_cruby) },
    fork: { title: "The same script in a forked child, process isolation",
            work: -> { Process.wait(fork { workloads.code_mode_in_cruby && exit!(0) }) } }
  }
)
