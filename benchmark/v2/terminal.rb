# frozen_string_literal: true

module Kobako
  module Bench
    module V2
      # The lines a session prints for its maintainer: each row's verdict,
      # the ratios the gate read, and the current version's segments.
      module Terminal
        module_function

        def lines(result)
          header = "gated: #{result["gated"]}  load: #{result["fingerprint"]["load"].inspect}"
          [header, *result["rows"].map { |row| line(row) }]
        end

        def line(row)
          current = row["current"]
          [row["id"].ljust(40), row["gate"].ljust(10), ratios(row["previous"], current),
           "time #{seconds(current["time"])}", segments(current["segments"]), row["note"]].compact.join("  ")
        end

        def ratios(previous, current)
          return "-" if previous.nil?

          %w[instructions allocations time].filter_map do |key|
            next if previous[key].nil? || current[key].nil?

            "#{key} #{format("%.3f", Gate.ratio(previous[key], current[key]))}x"
          end.join(" ")
        end

        def segments(segments)
          segments&.map { |name, value| "#{name} #{seconds(value)}" }&.join(" ")
        end

        def seconds(value)
          return format("%.1fms", value * 1e3) if value >= 1e-3

          format("%.1fus", value * 1e6)
        end
      end
    end
  end
end
