# frozen_string_literal: true

module Kobako
  module Bench
    module Sections
      # The figures that decide a choice of sandbox, each beside the same
      # measure in the other setups, then what the table leaves out.
      SUMMARY = Glance.new(
        corner: "Measure",
        columns: ["kobako", "Forked child", "Spawned Ruby"],
        lines: {
          "Next script in a running sandbox" => [figure(STEP), nil, nil],
          "First script in a new sandbox or process" => [
            figure("headline/h2-new-session-warm"), figure(STEP, "fork"), figure(STEP, "spawn")
          ],
          "Memory while idle" => [
            figure(IDLE, nil, "footprint"), figure(IDLE, "fork", "footprint"), figure(IDLE, "spawn", "footprint")
          ],
          "Compute script, one per core at once" => [figure(PARALLEL), figure(PARALLEL, "fork"), nil]
        },
        notes: [
          Sentence.new(
            text: "99%% of next scripts take at most %<p99>s.",
            figures: { p99: figure(STEP, nil, "p99") }
          ),
          Sentence.new(
            text: "The first sandbox in a new process takes %<cold>s. On a new machine it takes %<first>s, " \
                  "because kobako compiles the Guest Binary and caches it on disk.",
            figures: { cold: figure("headline/h2-new-session-cold"), first: figure("headline/h2-new-session-first") }
          ),
          Sentence.new(
            text: "The mruby VM runs the loop script in %<over>s the time of CRuby with YJIT off.",
            figures: { over: Ratio.new(over: figure("micro/vm-loop"), under: figure("micro/vm-loop", "CRuby")) }
          )
        ]
      )
    end
  end
end
