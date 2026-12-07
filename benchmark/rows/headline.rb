# frozen_string_literal: true

require_relative "../registry"
require_relative "../runaway"
require_relative "../sessions"
require_relative "../workloads"

# The headline rows: each answers one question an agent framework's author
# asks before choosing a sandbox.
workloads = Kobako::Bench::Workloads

Kobako::Bench.row(
  id: "headline/h1-code-mode-step", title: "One Code Mode step", unit: "time per step",
  sandbox: workloads.method(:code_mode_sandbox), step: workloads.method(:code_mode_step),
  references: {
    CRuby: { title: "CRuby running the same script, no isolation", work: workloads.method(:code_mode_in_cruby) },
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
  Kobako::Bench.row(
    id: "headline/h2-new-session-#{state}", unit: "time to the first step",
    **fields,
    sandbox: workloads.method(:code_mode_sandbox), step: workloads.method(:code_mode_step),
    references: { spawn: spawn_ruby }
  )
end

# Sessions side by side. Waiting on a model, each holds memory and little
# CPU; read after warming, as a long-lived host runs them, and never
# counted, as the threads' spin moves with the load. Every session holds a
# guest thread while it waits, so the process carries as many as wait, as
# a host expecting that many raises its limit.
sessions = Kobako::Bench::Sessions
waiting = { resident: { reading: :median, unit: :bytes }, cpu: { reading: :median, unit: :seconds } }
[10, 100, 1000].each do |callers|
  plain = Kobako::Bench::Workloads::Model.new
  Kobako::Bench.row(
    id: "headline/h3-waiting-#{callers}", title: "#{callers} sessions waiting on a model",
    unit: "memory per session, CPU per second waited", quantities: waiting, iterations: 1,
    sandbox: lambda { |_rate|
      model = Kobako::Bench::Workloads::Model.new
      [model, sessions.model_sandbox(model)]
    },
    step: lambda { |(model, sandbox)|
      sessions.carrying(callers) do
        sessions.waiting(model, callers) { sandbox.eval('LLM::Model.complete("next step")') }
      end
    },
    references: {
      threads: { title: "As many plain Ruby Threads waiting on the same model",
                 work: -> { sessions.waiting(plain, callers) { plain.complete("next step") } } }
    }
  )
end

# One run per core at once, in each GVL mode, compute-bound and spent on
# tool calls: set against the same runs one by one, and against plain Ruby
# Threads doing the same work.
{ "compute" => sessions::COMPUTE, "tool-calls" => sessions::TOOL_CALLS }.each do |work, script|
  %i[hold release].each do |gvl|
    single = nil
    store = Kobako::Bench::Workloads::KvStore.new
    Kobako::Bench.row(
      id: "headline/h3-parallel-#{work}-#{gvl}", title: "One #{work} run per core at once, gvl: :#{gvl}",
      unit: "time for every core's run", instructions: false, iterations: 10,
      sandbox: ->(_rate) { sessions.per_core(gvl) }, step: ->(sandboxes) { sessions.at_once(sandboxes, script) },
      references: {
        single: { title: "The same runs one by one on one Thread",
                  work: -> { sessions.one_by_one(single ||= sessions.per_core(gvl), script) } },
        CRuby: { title: "Plain Ruby Threads running the same script",
                 work: lambda {
                   Array.new(Etc.nprocessors) do
                     Thread.new { workloads.in_cruby(script, "KV::Store" => store) }
                   end.each(&:join)
                 } }
      }
    )
  end
end

# A script that will not stop. How far past its deadline a loop runs is
# set by where the deadline falls between the epoch ticks, so it is read
# at its largest; a memory bomb must stop; and a neighbour on another
# Thread, in either GVL mode, should barely notice.
runaway = Kobako::Bench::Runaway
kill = { title: "A spinning child process killed, from the signal to its reaping", work: -> { runaway.kill } }
Kobako::Bench.row(
  id: "headline/h4-runaway-loop", title: "A runaway loop past its timeout", unit: "time past the deadline",
  quantities: { overshoot: { reading: :max, unit: :seconds } }, iterations: 10,
  sandbox: ->(_rate) { Kobako::Sandbox.new(sample_rate: 0, timeout: runaway::TIMEOUT) },
  step: runaway.method(:overshoot), references: { kill: kill }
)

Kobako::Bench.row(
  id: "headline/h4-memory-bomb", title: "A memory bomb up to its cap", unit: "time until it stops",
  quantities: { stop: { reading: :median, unit: :seconds } }, iterations: 10,
  sandbox: ->(_rate) { Kobako::Sandbox.new(sample_rate: 0, memory_limit: runaway::MEMORY_LIMIT) },
  step: runaway.method(:bomb)
)

%i[hold release].each do |gvl|
  calm = nil
  Kobako::Bench.row(
    id: "headline/h4-neighbour-#{gvl}", title: "A Code Mode step beside a runaway loop, gvl: :#{gvl}",
    unit: "time per step", quantities: { step: { reading: :median, unit: :seconds } }, iterations: 1,
    sandbox: lambda { |_rate|
      [workloads.code_mode_sandbox(0, gvl: gvl),
       Kobako::Sandbox.new(sample_rate: 0, gvl: gvl, timeout: runaway::NEIGHBOUR_TIMEOUT)]
    },
    step: ->((neighbour, sandbox)) { runaway.neighbour(neighbour, sandbox) },
    references: {
      alone: { title: "The same step with no runaway beside it",
               work: -> { runaway.neighbour(calm ||= workloads.code_mode_sandbox(0, gvl: gvl)) } }
    }
  )
end
