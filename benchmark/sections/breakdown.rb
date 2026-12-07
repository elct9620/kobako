# frozen_string_literal: true

module Kobako
  module Bench
    module Sections
      # Steps a Sandbox runs, each split into the segments its recorded runs
      # show, and the spread of their step times.
      STEPS = {
        "Code Mode step" => STEP,
        "Cold start, process already built a Sandbox" => "headline/h2-new-session-warm",
        "`run` of a preloaded entry point" => "features/run",
        "Step that raises an error to the host" => "features/failed-step",
        "Hash of 1000 entries as the result" => "micro/result-hash-1000"
      }.freeze

      BREAKDOWN = Matrix.new(
        heading: "Step Segments", corner: "Step",
        text: "The trace of a recorded run divides each step into segments. " \
              "Setup builds the instance, Guest runs the script, Service runs the tools, and Wait is time off the CPU.",
        columns: { "Total" => TIME, "Setup" => "setup", "Guest" => "guest", "Service" => "service",
                   "Wait" => "wait" },
        rows: STEPS.transform_values { |id| %w[Total Setup Guest Service Wait].to_h { |column| [column, cell(id)] } },
        notes: [
          "Total is the mean time of a step without a recording. The segments are medians of 10 recorded runs.",
          "Guest includes the time of the Service calls, so the segments do not add up to Total."
        ]
      )

      DISTRIBUTION = Matrix.new(
        heading: "Latency Distribution", corner: "Step",
        text: "The values are the mean and two percentiles of the step times.",
        columns: { "Mean" => TIME, "p50" => "p50", "p99" => "p99" },
        rows: STEPS.transform_values { |id| %w[Mean p50 p99].to_h { |column| [column, cell(id)] } },
        notes: ["Each worker start gives its own p50 and p99. The table shows the median of the 10 starts."]
      )
    end
  end
end
