# frozen_string_literal: true

module Kobako
  module Bench
    module Sections
      CONCURRENCY_WORK = {
        "compute" => ["Compute Scaling", "Each compute run adds the squares of 20,000 numbers."],
        "tool-calls" => ["Tool-Call Scaling", "Each tool-call run makes 21 calls to the key-value tool."]
      }.freeze

      # Runs started at once, each on its own Sandbox and Thread, against
      # the same runs one after another, in either GVL mode, and the same
      # runs on one Sandbox all Threads share.
      AT_ONCE = CONCURRENCY_WORK.map do |work, (heading, text)|
        ids = [1, 2, 4, 8].to_h { |count| [count.to_s, ->(gvl) { "headline/h3-threads-#{count}-#{work}-#{gvl}" }] }
                          .merge("One per core" => ->(gvl) { "headline/h3-parallel-#{work}-#{gvl}" })
        rows = ids.transform_values do |id|
          { "Sequential" => cell(id.call(:release), "single"),
            "`gvl: :release`" => cell(id.call(:release)),
            "`gvl: :hold`" => cell(id.call(:hold)) }
        end
        Matrix.new(
          heading:, corner: "Runs", text: "#{text} The value is the time until all runs finish.",
          columns: { "Sequential" => TIME, "`gvl: :release`" => TIME, "`gvl: :hold`" => TIME },
          rows: rows.merge("One per core, one shared Sandbox" =>
                             { "`gvl: :release`" => cell("headline/h3-shared-#{work}-release") }),
          notes: ["Sequential runs use one Thread. The other runs use one Thread for each run, " \
                  "and one Sandbox for each run unless the Sandbox is shared."]
        )
      end.freeze

      # A String crossing the boundary, by its size and its way across.
      PAYLOAD = grid("The time that one String argument or result adds to a step.", "String size",
                     PAYLOADS.invert, { "Argument" => "argument", "Result" => "result" }) do |size, way|
        "micro/#{way}-#{size}"
      end

      # An Array of one type crossing the boundary, by that type and its way
      # across.
      ELEMENT = grid("The time that one Array of 1000 elements, as an argument or a result, adds to a step.",
                     "Element", ELEMENTS.invert,
                     { "Argument" => "argument", "Result" => "result" }) do |element, way|
        "micro/#{way}-#{element}-1000"
      end

      # Idle Sandboxes, by their number.
      IDLE_SANDBOXES = list("The memory that each idle Sandbox does not share.",
                            "Idle Sandboxes", "Memory per Sandbox",
                            { "10" => "headline/h3-idle-10", "100" => "headline/h3-idle-100", "1000" => IDLE },
                            "footprint")

      # What a call costs as its payload grows, and what a Sandbox holds as
      # their number grows: values with no counterpart to compare with,
      # shown beside the previous release. Waiting sessions grow beside
      # forked children in the isolation comparison instead.
      GROWTH = [
        PAYLOAD.with(heading: "Payload Size"),
        IDLE_SANDBOXES.with(heading: "Instance Count")
      ].freeze

      # A Code Mode step on one Thread while an infinite loop spins on another.
      NEIGHBOUR = Matrix.new(
        heading: "Noisy Neighbor", corner: "GVL mode",
        text: "One Thread runs Code Mode steps. Another Thread runs a loop that stops at its 500 ms timeout. " \
              "The value is the time of one step.",
        columns: { "No loop" => "step", "Loop on another Thread" => "step" },
        rows: %i[hold release].to_h do |gvl|
          ["`gvl: :#{gvl}`", { "No loop" => cell("headline/h4-neighbour-#{gvl}", "alone"),
                               "Loop on another Thread" => cell("headline/h4-neighbour-#{gvl}") }]
        end,
        notes: []
      )

      SCALING = [*AT_ONCE, *GROWTH, NEIGHBOUR].freeze
    end
  end
end
