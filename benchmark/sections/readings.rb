# frozen_string_literal: true

module Kobako
  module Bench
    module Sections
      # Sessions and runs in one process: what waiting sessions and idle
      # Sandboxes hold as their number grows, and how runs at once scale.
      CONCURRENCY = [
        list("The memory that each session does not share while all sessions wait.", "Sessions waiting",
             "Memory per session", COUNTS.to_h { |count| [count.to_s, "headline/h3-waiting-#{count}"] }, "footprint"),
        list("The CPU time that all sessions use together in each second that they wait.", "Sessions waiting",
             "CPU time per second", COUNTS.to_h { |count| [count.to_s, "headline/h3-waiting-#{count}"] }, "cpu"),
        IDLE_SANDBOXES,
        *AT_ONCE.map { |matrix| matrix.with(heading: nil) }
      ].freeze

      # Every reading, one group per part of kobako measured.
      READINGS = [
        Group.new(heading: "Startup", text: "A cold start builds a Sandbox and runs its first step.",
                  tables: [
                    list("The time of a cold start.", "Cold start", "Time",
                         { "Empty compile cache" => "headline/h2-new-session-first",
                           "First in a new process" => "headline/h2-new-session-cold",
                           "Process already built a Sandbox" => "headline/h2-new-session-warm" })
                  ]),
        Group.new(heading: "Invocation", text: "Steps in a Sandbox that runs again.",
                  tables: [
                    list("The time of one step.", "Step", "Time per step",
                         { "Code Mode step, four tool calls" => STEP,
                           "Script of 1 statement" => "micro/script-1",
                           "`run` of a preloaded entry point, 4 KiB String argument" => "features/run",
                           "Step that raises an error to the host" => "features/failed-step",
                           "Step whose result is a Hash of 1000 entries" => "micro/result-hash-1000" }),
                    list("The time that each option adds to a step.", "Option", "Time added",
                         { "Mount and egress grants" => "micro/grants",
                           "Trace recording of the step" => "micro/recording" }),
                    list("The time that each preloaded snippet adds to a run.", "Preloaded snippets",
                         "Time per snippet", { "8" => "features/preload-k8", "64" => "features/preload-k64" })
                  ]),
        Group.new(heading: "Boundary", text: "Calls and values that cross the Sandbox boundary.",
                  tables: [
                    list("The time of one call from the guest to the host.", "Call", "Time per call",
                         { "Service call" => "micro/service-call-k20",
                           "Service call that yields to a guest block" => "micro/service-yield-k20",
                           "Service call that yields 1000 times, per yield" => "micro/service-yield-k1000",
                           "Service yield to a block that breaks" => "micro/service-yield-break-k20",
                           "Service yield to a block that calls and breaks" => "micro/service-yield-nested-break-k20",
                           "Service yield to a block that raises" => "micro/service-yield-raise-k20",
                           "Call on a Handle" => "micro/handle-call-k20",
                           "Call on a Handle that a Handle call returned" => "micro/handle-chain-k20" }),
                    list("The time of one call on a Handle while the run holds many Handles.", "Handles held",
                         "Time per call",
                         { "1000" => "micro/handle-call-held-1000-k1000",
                           "10000" => "micro/handle-call-held-10000-k10000" }),
                    PAYLOAD,
                    ELEMENT,
                    list("The time that each level of Array nesting adds to a 1 KiB String result.", "Arrays deep",
                         "Time per level", { "1" => "micro/result-depth-1", "64" => "micro/result-depth-64" }),
                    list("The time that 32 bound Services add to a step.", "Names", "Time added",
                         { "Each at the top level" => "micro/bindings-32-top-level",
                           "All in one namespace" => "micro/bindings-32-one-namespace",
                           "Each in a namespace of its own" => "micro/bindings-32-namespace-each" })
                  ]),
        Group.new(heading: "Filesystem", text: "File operations of a guest.", tables: FILESYSTEM),
        Group.new(heading: "Network", text: "Network operations of a guest.", tables: NETWORK),
        Group.new(heading: "Memory", text: "Memory of the process that uses kobako.",
                  tables: [
                    list("The memory that each use adds to the process and does not share.", "Use", "Memory added",
                         { "First Sandbox in a process" => "headline/h3-memory-first-sandbox",
                           "10,000 more steps on one Sandbox" => "headline/h3-memory-growth-10000",
                           "1 MiB less 1 KiB result kept" => "headline/h3-memory-holding-1mib" }, "footprint")
                  ]),
        Group.new(heading: "Concurrency", text: "Sessions and runs at the same time in one process.",
                  tables: CONCURRENCY),
        Group.new(heading: "Limits", text: "Scripts that do not stop, and a step next to one.",
                  tables: [
                    list("The time until kobako stops each script.", "Script", "Time to stop",
                         { "Infinite loop, time past its 50 ms timeout, max" => cell(RUNAWAY, nil, "overshoot"),
                           "Memory bomb, time until the memory limit stops it" =>
                             cell("headline/h4-memory-bomb", nil, "stop") }),
                    NEIGHBOUR.with(heading: nil)
                  ]),
        Group.new(heading: "Guest", text: "Scripts in the mruby VM of the guest.",
                  tables: [
                    list("The time of each script or operation, less the time of an empty script.", "Work", "Time",
                         { "Loop script" => "micro/vm-loop", "String script" => "micro/vm-string",
                           "`puts` of a 36-byte line" => "features/stdout-k100",
                           "`$stderr.puts` of a line" => "features/stderr-k100",
                           "Raise and rescue of one exception" => "features/raise-rescue-k20",
                           "One Regexp match" => "features/regexp-k20",
                           "One `JSON.generate` of a small document" => "features/json-generate-k20",
                           "One `JSON.parse` of the same document" => "features/json-parse-k20" }),
                    list("The time that a longer script adds to a script of 1 statement.", "Statements", "Time added",
                         [20, 100, 400].to_h { |count| [count.to_s, "micro/script-#{count}"] })
                  ])
      ].freeze
    end
  end
end
