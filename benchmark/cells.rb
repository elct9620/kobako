# frozen_string_literal: true

require_relative "registry"
require_relative "sections"
require_relative "units"

module Kobako
  module Bench
    # One quantity of one row as a result holds it: kobako's own value, a
    # reference's, how far kobako's spread between worker starts, and what
    # it is over the previous release's. +result+ is the row's entry in a
    # result, +quantity+ the time, a percentile or a segment of it, or a
    # quantity the row reports.
    Cells = Struct.new(:row, :result, :quantity) do
      # kobako's value, or the value of reference +source+ when one is named.
      def value(source = nil)
        return side_value(result["current"]) if source.nil?

        reference = result["references"][source.to_s]
        reference.is_a?(Hash) ? reference[quantity] : reference
      end

      # +value+ as its unit shows it, to +count+ significant figures, or a
      # dash when there is none.
      def show(value, count = 3)
        return "—" if value.nil?

        Units.show(value, time? ? :seconds : registered_row.quantities.fetch(quantity).unit, count)
      end

      # kobako's value, to no more figures than its spread allows, as a
      # sentence quotes it.
      def rounded_value = show(value, Units.significant(spread))

      # kobako's value as a table shows it, its spread beside it, as
      # benchstat shows a value and its variation in one cell, and marked
      # "loaded" when a start ran with the machine busy.
      def value_with_spread
        text = [rounded_value, ("± #{Units.percent(spread)}" if spread)].compact.join(" ")
        result["current"]["loaded"] ? "#{text} (loaded)" : text
      end

      # The coefficient of variation of kobako's value across worker starts,
      # a fraction, or +nil+ when fewer than two starts read it.
      def spread = Units.spread(result["current"].fetch("samples", []).filter_map { |side| side_value(side) })

      # kobako's value over the previous release's: "new" when the row did
      # not run there, and a dash for a value read at its largest.
      def against_previous
        return "new" if result["previous"].nil?
        return "unstable" if result["gate"] == "unstable"
        return "—" if largest?

        Units.ratio(value, side_value(result["previous"]))
      end

      def largest? = !time? && registered_row.quantities.fetch(quantity).reading == :max

      private

      def time? = Sections::TIMES.include?(quantity)

      def registered_row = Bench.fetch_row(row)

      # A time is the row's own, a percentile of its steps, or a segment of
      # its sampled runs.
      def side_value(side)
        return side.fetch("quantities", side)[quantity] unless time?

        side[quantity] || side.dig("segments", quantity)
      end
    end
  end
end
