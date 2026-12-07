# frozen_string_literal: true

require_relative "../memory"
require_relative "../parent"
require_relative "../registry"
require_relative "../runaway"
require_relative "../sessions"
require_relative "../workloads"

# The headline rows: each answers one question an agent framework's author
# asks before choosing a sandbox.
workloads = Kobako::Bench::Workloads
# The references that isolate a step by process start from a small
# process of their own, so the rows run before them in a worker never
# slow their forks.
parent = Kobako::Bench::Parent

Kobako::Bench.row(
  id: "headline/h1-code-mode-step", title: "One Code Mode step", unit: "time per step",
  sandbox: workloads.method(:code_mode_sandbox), step: workloads.method(:code_mode_step),
  references: {
    CRuby: { title: "CRuby running the same script, no isolation", work: workloads.method(:code_mode_in_cruby) },
    fork: { title: "The same script in a forked child, process isolation",
            work: parent.work(:Isolation, :fork_step) },
    spawn: { title: "The same script in a newly spawned Ruby process, process isolation",
             work: parent.work(:Isolation, :spawn_step) }
  }
)

# A new session, from building its Sandbox to its first step: the first
# on a machine whose cache is empty, the first in a process whose cache is
# warm on disk, and another in a process that already built one.
# Only the warm one is counted: the others start a process for every
# sample, whose counts are mostly Ruby booting.
{ "first" => { worker: :alone, cache: :empty, instructions: false, title: "First session on the machine" },
  "cold" => { worker: :alone, cache: :primed, instructions: false, title: "First session in a process" },
  "warm" => { fresh: true, title: "Another session in the process" } }.each do |state, fields|
  Kobako::Bench.row(
    id: "headline/h2-new-session-#{state}", unit: "time to the first step",
    **fields,
    sandbox: workloads.method(:code_mode_sandbox), step: workloads.method(:code_mode_step)
  )
end

# Sessions side by side. Waiting on a model, each holds memory and little
# CPU; read after warming, as a long-lived host runs them, and never
# counted, as the threads' spin moves with the load. Every session holds a
# guest thread while it waits, so the process carries as many as wait, as
# a host expecting that many raises its limit.
sessions = Kobako::Bench::Sessions
waiting = { footprint: { reading: :median, unit: :bytes }, cpu: { reading: :median, unit: :seconds } }
[10, 100, 1000].each do |callers|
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
      fork: { title: "As many forked children, each waiting after one step",
              work: parent.work(:Isolation, :waiting_forks, callers) }
    }
  )
end

# Units kept idle, one per tenant, each after it has run once: Sandboxes,
# and the forked children and spawned processes the other ways to isolate
# a step keep. Read in a worker of its own, as memory a warmed worker freed
# would be reused.
Kobako::Bench.row(
  id: "headline/h3-idle-1000", title: "1000 Sandboxes kept idle", unit: "memory per Sandbox",
  quantities: { footprint: { reading: :median, unit: :bytes } }, iterations: 1, worker: :alone,
  sandbox: ->(_rate) {}, step: ->(_) { sessions.idle(1000) },
  references: {
    fork: { title: "Forked children kept idle", work: parent.work(:Isolation, :idle_forks) },
    spawn: { title: "Spawned Ruby processes kept idle", work: parent.work(:Isolation, :idle_spawns) }
  }
)

# Fewer idle Sandboxes, to show whether the memory each adds holds as their
# number grows.
[10, 100].each do |count|
  Kobako::Bench.row(
    id: "headline/h3-idle-#{count}", title: "#{count} Sandboxes kept idle", unit: "memory per Sandbox",
    quantities: { footprint: { reading: :median, unit: :bytes } }, iterations: 1, worker: :alone,
    sandbox: ->(_rate) {}, step: ->(_) { sessions.idle(count) }
  )
end

# The memory a process holds as it uses kobako: what its first Sandbox
# adds, what it holds more after many steps on one Sandbox, and what it
# holds while it keeps a large result.
memory = Kobako::Bench::Memory
{ "first-sandbox" => ["The first Sandbox in a process", -> { memory.first_sandbox }],
  "growth-10000" => ["10,000 more steps on one Sandbox", -> { memory.growth(10_000) }],
  "holding-1mib" => ["A 1 MiB less 1 KiB result kept", -> { memory.holding((1024 * 1024) - 1024) }] }
  .each do |name, (title, read)|
  Kobako::Bench.row(
    id: "headline/h3-memory-#{name}", title: title, unit: "memory added",
    quantities: { footprint: { reading: :median, unit: :bytes } }, iterations: 1, worker: :alone,
    sandbox: ->(_rate) {}, step: ->(_) { read.call }
  )
end

# Fewer runs at once than there are cores, in each GVL mode, to show how
# the time grows toward one per core.
[1, 2, 4, 8].product(%w[compute tool-calls], %i[hold release]).each do |threads, work, gvl|
  script = work == "compute" ? sessions::COMPUTE : sessions::TOOL_CALLS
  single = nil
  Kobako::Bench.row(
    id: "headline/h3-threads-#{threads}-#{work}-#{gvl}", title: "#{threads} #{work} runs at once, gvl: :#{gvl}",
    unit: "time for every run", instructions: false, iterations: 10,
    sandbox: ->(_rate) { sessions.sandboxes(threads, gvl) },
    step: ->(sandboxes) { sessions.at_once(sandboxes, script) },
    references: {
      single: { title: "The same runs started one after another on one Thread",
                work: -> { sessions.one_by_one(single ||= sessions.sandboxes(threads, gvl), script) } }
    }
  )
end

# One run per core at once, in each GVL mode, compute-bound and spent on
# tool calls: set against the same runs one by one, and against forked
# children doing the same work in parallel.
{ "compute" => sessions::COMPUTE, "tool-calls" => sessions::TOOL_CALLS }.each do |work, script|
  %i[hold release].each do |gvl|
    single = nil
    Kobako::Bench.row(
      id: "headline/h3-parallel-#{work}-#{gvl}", title: "One #{work} run per core at once, gvl: :#{gvl}",
      unit: "time for every core's run", instructions: false, iterations: 10,
      sandbox: ->(_rate) { sessions.per_core(gvl) }, step: ->(sandboxes) { sessions.at_once(sandboxes, script) },
      references: {
        single: { title: "The same runs started one after another on one Thread",
                  work: -> { sessions.one_by_one(single ||= sessions.per_core(gvl), script) } },
        fork: { title: "One forked child per core running the same script in CRuby",
                work: parent.work(:Isolation, :parallel_forks, script) }
      }
    )
  end

  # The same runs, one per core, on one Sandbox all Threads share, as a
  # server shares one Sandbox across its requests.
  Kobako::Bench.row(
    id: "headline/h3-shared-#{work}-release", title: "One #{work} run per core on one shared Sandbox",
    unit: "time for every core's run", instructions: false, iterations: 10,
    sandbox: ->(_rate) { [sessions.sandboxes(1, :release).first] * Etc.nprocessors },
    step: ->(sandboxes) { sessions.at_once(sandboxes, script) }
  )
end

# A script that will not stop. How far past its deadline a loop runs is
# set by where the deadline falls between the epoch ticks, so it is read
# at its largest; a memory bomb must stop; and a neighbour on another
# Thread, in either GVL mode, should barely notice.
runaway = Kobako::Bench::Runaway
kill = { title: "A spinning child process killed, from the signal to its reaping", work: parent.work(:Runaway, :kill) }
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
