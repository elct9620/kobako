# frozen_string_literal: true

module Kobako
  module Bench
    # One version's row across a session's worker starts: the median of
    # each quantity and of each start's step-time percentiles, the spread
    # of the quantity the row is judged by, and every start's raw values.
    # The spread is taken between starts, never between the steps inside
    # one, as those share a process and are no independent samples. A row
    # reporting its own quantities reads each as it declares, its median or
    # its maximum.
    module Summary
      QUANTITIES = %w[time instructions allocations].freeze
      # A start's percentiles of its step times, read like the quantities
      # but never judged.
      PERCENTILES = %w[p50 p99].freeze

      module_function

      # +quantities+ are the row's declared Row::Quantity values by name,
      # none for a timed row.
      def of(samples, quantities = {})
        return quantity_summary(samples, quantities) unless quantities.empty?

        values = [*QUANTITIES, *PERCENTILES].to_h { |key| [key, samples.map { |sample| sample[key] }] }
        {
          **values.transform_values { |series| median(series) },
          "spread" => spread(values),
          "segments" => segments(samples),
          "loaded" => loaded?(samples),
          "samples" => samples.map { |sample| sample.slice(*QUANTITIES, *PERCENTILES, "paired", "load", "loaded") }
        }
      end

      def quantity_summary(samples, quantities)
        values = samples.map { |sample| sample["quantities"] }
        {
          "quantities" => read(values, quantities),
          "spread" => quantities.keys.map { |name| dispersion(values.map { |value| value[name] }) }.max,
          "loaded" => loaded?(samples),
          "samples" => samples.map { |sample| sample.slice("quantities", "load", "loaded") }
        }
      end

      # Each declared quantity across +values+, Hashes of them by name, read
      # as it declares.
      def read(values, quantities)
        quantities.to_h do |name, quantity|
          series = values.map { |value| value.fetch(name) }
          [name, quantity.reading == :max ? series.max : median(series)]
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
        counts = values.values_at("instructions", "allocations")
        basis = counts.all? { |series| series.none?(&:nil?) } ? counts : [values["time"]]
        basis.map { |series| dispersion(series) }.max
      end

      def segments(samples)
        entries = samples.filter_map { |sample| sample["segments"] }
        return if entries.empty?

        entries.first.keys.to_h { |key| [key, median(entries.map { |segments| segments[key] })] }
      end

      def median(series) = series.none?(&:nil?) ? quantile(series, 0.5) : nil

      # True when a start's sample ran under load after every attempt.
      def loaded?(samples) = samples.any? { |sample| sample["loaded"] }

      # The interquartile range over the median's size, as a paired
      # difference may lie below zero.
      def dispersion(series)
        middle = quantile(series, 0.5)
        middle.zero? ? 0.0 : (quantile(series, 0.75) - quantile(series, 0.25)) / middle.abs
      end

      # The +fraction+ quantile of +series+, interpolated between ranks.
      def quantile(series, fraction)
        sorted_series = series.sort
        rank = fraction * (sorted_series.size - 1)
        low = sorted_series[rank.floor]
        low + ((sorted_series[rank.ceil] - low) * (rank - rank.floor))
      end
    end
  end
end
