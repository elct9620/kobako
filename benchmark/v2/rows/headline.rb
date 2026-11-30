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

# A new session, from building its Sandbox to its first step: the first
# on a machine whose cache is empty, the first in a process whose cache is
# warm on disk, and another in a process that already built one.
spawn_ruby = {
  title: "Spawning `ruby -e nil` and waiting for it, a subprocess sandbox's boot",
  work: -> { Process.wait(spawn({ "RUBYOPT" => nil }, RbConfig.ruby, "-e", "nil")) }
}
# Only the warm one is counted: the others start a process for every
# sample, whose counts are mostly Ruby booting.
{ "first" => { worker: :alone, cache: :empty, instructions: false, title: "First session on the machine" },
  "cold" => { worker: :alone, cache: :primed, instructions: false, title: "First session in a process" },
  "warm" => { fresh: true, title: "Another session in the process" } }.each do |state, fields|
  Kobako::Bench::V2.row(
    id: "headline/h2-new-session-#{state}", unit: "time to the first step",
    **fields,
    sandbox: workloads.method(:code_mode_sandbox), step: workloads.method(:code_mode_step),
    references: { spawn: spawn_ruby }
  )
end
