# frozen_string_literal: true

module Kobako
  module Bench
    # How a raw value reads to a person: seconds in the unit that keeps the
    # number at or above one, bytes in binary units, both to three
    # significant figures unless fewer are asked for, so a value shows no
    # more precision than its spread allows. The results keep raw values;
    # only what prints them comes here.
    module Units
      SECONDS = [[1.0, "s"], [1e-3, "ms"], [1e-6, "µs"], [1e-9, "ns"]].freeze
      BYTES = [[1024.0**3, "GiB"], [1024.0**2, "MiB"], [1024.0, "KiB"], [1.0, "B"]].freeze

      module_function

      # A value this close below a step rounds up to it, so it shows as 1.00
      # of the larger unit rather than 1000 of the smaller.
      ROUNDS_UP = 1 - 0.0005

      # +value+ as +unit+ shows it, +:seconds+ or +:bytes+, to +count+
      # significant figures.
      def show(value, unit, count = 3)
        steps = unit == :bytes ? BYTES : SECONDS
        scale, name = steps.find { |step, _| value.abs >= step * ROUNDS_UP } || steps.last
        "#{figures(value / scale, count)} #{name}"
      end

      # The significant figures a value spreading by +spread+, a fraction
      # of itself, holds: the last one is the first the spread reaches, so
      # a 50% spread keeps one and a 5% spread two. Three when the spread
      # is unknown or nothing.
      def significant(spread)
        return 3 if spread.nil? || spread.zero?

        ((-Math.log10(spread)).floor + 1).clamp(1, 3)
      end

      RATE = [[1e6, "M"], [1e3, "k"], [1.0, ""]].freeze

      # How many times a second something taking +seconds+ runs, as
      # "<figures><prefix>/s".
      def rate(seconds)
        return "—" if seconds.nil? || seconds.zero?

        per_second = 1.0 / seconds
        scale, prefix = RATE.find { |step, _| per_second >= step * ROUNDS_UP } || RATE.last
        "#{figures(per_second / scale)}#{prefix}/s"
      end

      # +after+ over +before+, as "<figures>×", or a dash when either is
      # missing or +before+ is zero.
      def ratio(after, before)
        return "—" if after.nil? || before.nil? || before.zero?

        "#{figures(after / before, 2)}×"
      end

      # The coefficient of variation of +values+, a fraction, or +nil+ when
      # fewer than two were read or they average zero. A difference may
      # average below zero, so the spread is over the mean's size.
      def spread(values)
        mean = values.sum.to_f / values.size unless values.size < 2
        deviation(values, mean) / mean.abs unless mean.nil? || mean.zero?
      end

      # A spread as a percentage, or a dash when there is none.
      def percent(spread) = spread ? "#{figures(spread * 100, 2)}%" : "—"

      # The sample standard deviation of +values+ about +mean+.
      def deviation(values, mean) = Math.sqrt(values.sum { |value| (value - mean)**2 } / (values.size - 1))

      # +value+ to +count+ significant figures, rounding the digits left of
      # the point too, as 852 to two reads 850.
      def figures(value, count = 3)
        return "0" if value.zero?

        rounded_value = value.round(digits(value, count))
        format("%.#{[digits(rounded_value, count), 0].max}f", rounded_value)
      end

      # The place +count+ significant figures of +value+ round at: decimals
      # when positive, tens and beyond when negative.
      def digits(value, count) = count - 1 - Math.log10(value.abs).floor
    end
  end
end
