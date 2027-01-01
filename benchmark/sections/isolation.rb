# frozen_string_literal: true

module Kobako
  module Bench
    module Sections
      # The ways to isolate an agent's step, each running the same Code Mode
      # step, stopping the same infinite loop, kept idle, run one per core,
      # and kept waiting the same way. kobako is set beside process
      # isolation alone, as a run with no isolation is not a choice of
      # sandbox.
      ISOLATION = [
        Matrix.new(
          heading: "Latency", corner: "Setup",
          text: "A cold start builds a new instance and runs one Code Mode step in it. " \
                "A warm start runs one more step in the same instance. " \
                "The stop time is how long an infinite loop continues after the setup starts to stop it.",
          columns: { "Cold start" => TIME, "Warm start" => TIME, "Stop time, max" => "overshoot" },
          rows: {
            "Forked child" => { "Cold start" => cell(STEP, "fork"), "Stop time, max" => cell(RUNAWAY, "kill") },
            "Spawned Ruby process" => { "Cold start" => cell(STEP, "spawn"),
                                        "Stop time, max" => cell(RUNAWAY, "kill") },
            "kobako" => { "Cold start" => cell("headline/h2-new-session-warm"), "Warm start" => cell(STEP),
                          "Stop time, max" => cell(RUNAWAY) }
          },
          notes: [
            "A process runs only one step, so it has no warm start (n/a).",
            "For kobako, the stop time is the time after its 50 ms timeout.",
            "For a process, the stop time is from `SIGKILL` until the parent gets its exit status.",
            "The kobako cold start is in a process that already built a Sandbox. " \
            "The Summary gives the first cold start.",
            "Each child process starts from a small Ruby process that has no Sandbox."
          ]
        ),
        Matrix.new(
          heading: "Idle Memory", corner: "Setup",
          text: "Each instance runs one Code Mode step and then stays alive with no work. " \
                "The value is the memory that the instance does not share with other instances.",
          columns: { "Memory per idle instance" => "footprint" },
          rows: {
            "Forked child" => { "Memory per idle instance" => cell(IDLE, "fork") },
            "Spawned Ruby process" => { "Memory per idle instance" => cell(IDLE, "spawn") },
            "kobako" => { "Memory per idle instance" => cell(IDLE) }
          },
          notes: [
            "The measurement is `phys_footprint` on macOS and `Private_Dirty` from `smaps_rollup` on Linux.",
            "It does not include the pages that a forked child shares with its parent, or shared library code.",
            "The benchmark keeps 1000 Sandboxes, or 5 child processes, alive at the same time."
          ]
        ),
        Matrix.new(
          heading: "Parallel Runs", corner: "Setup",
          text: "Each setup runs one script per CPU core at the same time. " \
                "The value is the time until all runs finish.",
          columns: { "Compute runs" => TIME, "Tool-call runs" => TIME },
          rows: {
            "Forked child per core" => { "Compute runs" => cell(PARALLEL, "fork"),
                                         "Tool-call runs" => cell(PARALLEL_TOOLS, "fork") },
            "kobako, `gvl: :release`" => { "Compute runs" => cell(PARALLEL), "Tool-call runs" => cell(PARALLEL_TOOLS) }
          },
          notes: [
            "A compute run adds the squares of 20,000 numbers. A tool-call run makes 21 calls to the key-value tool.",
            "kobako uses one Thread and one Sandbox for each run. The time of a forked child includes its fork."
          ]
        ),
        Comparison.new(
          heading: "Memory of Waiting Sessions", corner: "Sessions waiting",
          text: "Each session runs one step and then waits for an answer, as an agent waits for an LLM. " \
                "Each forked child does the same. " \
                "The value is the memory that each session does not share while all sessions wait.",
          entries: COUNTS.map { |count| waiting_overhead(count, "footprint") }, notes: []
        ),
        Comparison.new(
          heading: "CPU of Waiting Sessions", corner: "Sessions waiting",
          text: "The same sessions and forked children wait. " \
                "The value is the CPU time that all of them use together in each second that they wait.",
          entries: COUNTS.map { |count| waiting_overhead(count, "cpu") },
          notes: ["The benchmark reads the CPU time of each forked child from outside, so the child stays asleep."]
        )
      ].freeze
    end
  end
end
