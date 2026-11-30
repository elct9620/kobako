# frozen_string_literal: true

require_relative "registry"
require_relative "units"

module Kobako
  module Bench
    module V2
      # The lines a session prints for its maintainer: each row's verdict,
      # the ratios the gate read, and the current version's segments, or the
      # quantities a row reports in their own units.
      module Terminal
        module_function

        def lines(result)
          header = "gated: #{result["gated"]}  load: #{result["fingerprint"]["load"].inspect}"
          [header, *result["rows"].map { |row| line(row) }]
        end

        def line(row)
          current = row["current"]
          [row["id"].ljust(40), row["gate"].ljust(10), ratios(row["previous"], current),
           values(row["id"], current), row["note"]].compact.join("  ")
        end

        def values(id, current)
          reported = current["quantities"]
          return "time #{seconds(current["time"])} #{segments(current["segments"])}".strip unless reported

          quantities = V2.fetch_row(id).quantities
          reported.map { |name, value| "#{name} #{Units.show(value, quantities[name].unit)}" }.join(" ")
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

        def seconds(value) = Units.show(value, :seconds)
      end
    end
  end
end
