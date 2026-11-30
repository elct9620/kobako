# frozen_string_literal: true

module Kobako
  module Bench
    module V2
      # One version's row across a session's worker starts: the median of
      # each quantity, the spread of the quantity the row is judged by, and
      # every start's raw values. The spread is taken between starts, never
      # between the steps inside one, as those share a process and are no
      # independent samples. A row reporting its own quantities reads each as
      # it declares, its median or its maximum.
      module Summary
        QUANTITIES = %w[time instructions allocations].freeze

        module_function

        # +quantities+ are the row's declared Row::Quantity values by name,
        # none for a timed row.
        def of(samples, quantities = {})
          return reported(samples, quantities) unless quantities.empty?

          values = QUANTITIES.to_h { |key| [key, samples.map { |sample| sample[key] }] }
          {
            **values.transform_values { |series| median(series) },
            "spread" => spread(values),
            "segments" => segments(samples),
            "samples" => samples.map { |sample| sample.slice(*QUANTITIES, "paired") }
          }
        end

        def reported(samples, quantities)
          values = samples.map { |sample| sample["quantities"] }
          {
            "quantities" => read(values, quantities),
            "spread" => quantities.keys.filter_map { |name| spread_of(values.map { |value| value[name] }) }.max || 0.0,
            "samples" => values.map { |value| { "quantities" => value } }
          }
        end

        # Each declared quantity across +values+, Hashes of them by name, read
        # as it declares; +nil+ when a start could not read it.
        def read(values, quantities)
          quantities.to_h do |name, quantity|
            series = values.map { |value| value.fetch(name) }
            [name, quantity.reading == :max ? maximum(series) : median(series)]
          end
        end

        # A reference's value across the starts: its median time, or each of
        # a quantity row's quantities read as declared.
        def reference(series, quantities)
          quantities.empty? ? median(series) : read(series, quantities)
        end

        # The counts' spread when they were read, the time's otherwise: the
        # interquartile range over the median.
        def spread(values)
          counted = values.values_at("instructions", "allocations")
          judged = counted.all? { |series| series.none?(&:nil?) } ? counted : [values["time"]]
          judged.map { |series| dispersion(series) }.max
        end

        def segments(samples)
          recorded = samples.filter_map { |sample| sample["segments"] }
          return if recorded.empty?

          recorded.first.keys.to_h { |key| [key, median(recorded.map { |segments| segments[key] })] }
        end

        def median(series) = series.none?(&:nil?) ? quantile(series, 0.5) : nil

        def maximum(series) = series.none?(&:nil?) ? series.max : nil

        # The dispersion of a quantity some start could not read is unknown.
        def spread_of(series) = series.none?(&:nil?) ? dispersion(series) : nil

        def dispersion(series)
          middle = quantile(series, 0.5)
          middle.zero? ? 0.0 : (quantile(series, 0.75) - quantile(series, 0.25)) / middle
        end

        # The +fraction+ quantile of +series+, interpolated between ranks.
        def quantile(series, fraction)
          sorted = series.sort
          rank = fraction * (sorted.size - 1)
          low = sorted[rank.floor]
          low + ((sorted[rank.ceil] - low) * (rank - rank.floor))
        end
      end
    end
  end
end
