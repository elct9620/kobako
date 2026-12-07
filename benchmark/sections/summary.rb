# frozen_string_literal: true

module Kobako
  module Bench
    module Sections
      # The figures that decide a choice of sandbox, each with what it is
      # compared with.
      SUMMARY = [
        Sentence.new(
          text: "A warm start of a Code Mode step takes %<step>s. 99%% of these steps take at most %<p99>s.",
          figures: { step: figure(STEP), p99: figure(STEP, nil, "p99") }
        ),
        Sentence.new(
          text: "A cold start takes %<warm>s in a process that already built a Sandbox. " \
                "A forked child takes %<fork>s, and a spawned Ruby process takes %<spawn>s.",
          figures: { warm: figure("headline/h2-new-session-warm"), fork: figure(STEP, "fork"),
                     spawn: figure(STEP, "spawn") }
        ),
        Sentence.new(
          text: "The first cold start in a new process takes %<cold>s. " \
                "The first on a machine takes %<first>s, " \
                "because kobako compiles the Guest Binary and caches it on disk.",
          figures: { cold: figure("headline/h2-new-session-cold"), first: figure("headline/h2-new-session-first") }
        ),
        Sentence.new(
          text: "An idle Sandbox uses %<idle>s of memory. An idle forked child uses %<fork>s.",
          figures: { idle: figure(IDLE, nil, "footprint"), fork: figure(IDLE, "fork", "footprint") }
        ),
        Sentence.new(
          text: "kobako stops an infinite loop at most %<overshoot>s after its timeout. " \
                "A `SIGKILL` stops a child process in %<kill>s.",
          figures: { overshoot: figure(RUNAWAY, nil, "overshoot"), kill: figure(RUNAWAY, "kill", "overshoot") }
        ),
        Sentence.new(
          text: "With `gvl: :release`, one compute run per core takes %<parallel>s when all run at the same time. " \
                "One forked child per core takes %<fork>s.",
          figures: { parallel: figure(PARALLEL), fork: figure(PARALLEL, "fork") }
        ),
        Sentence.new(
          text: "The mruby VM runs the loop script in %<vm>s. This is %<over>s the time of CRuby with YJIT off.",
          figures: { vm: figure("micro/vm-loop"),
                     over: Ratio.new(over: figure("micro/vm-loop"), under: figure("micro/vm-loop", "CRuby")) }
        )
      ].freeze
    end
  end
end
