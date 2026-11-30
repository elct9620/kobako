# frozen_string_literal: true

module Kobako
  module Bench
    module V2
      # How a raw value reads to a person: seconds in the unit that keeps the
      # number at or above one, bytes in binary units, both to three
      # significant figures. The results keep raw values; only what prints
      # them comes here.
      module Units
        SECONDS = [[1.0, "s"], [1e-3, "ms"], [1e-6, "µs"], [1e-9, "ns"]].freeze
        BYTES = [[1024.0**3, "GiB"], [1024.0**2, "MiB"], [1024.0, "KiB"], [1.0, "B"]].freeze

        module_function

        # A value this close below a step rounds up to it, so it shows as 1.00
        # of the larger unit rather than 1000 of the smaller.
        ROUNDS_UP = 1 - 0.0005

        # +value+ as +unit+ shows it, +:seconds+ or +:bytes+; a value the
        # platform could not read shows as a dash.
        def show(value, unit)
          return "—" if value.nil?

          steps = unit == :bytes ? BYTES : SECONDS
          scale, name = steps.find { |step, _| value.abs >= step * ROUNDS_UP } || steps.last
          "#{figures(value / scale)} #{name}"
        end

        # +value+ to +count+ significant figures.
        def figures(value, count = 3)
          return "0" if value.zero?

          rounded = value.round(decimals(value, count))
          format("%.#{decimals(rounded, count)}f", rounded)
        end

        # The decimals that keep +count+ significant figures of +value+.
        def decimals(value, count)
          [count - 1 - Math.log10(value.abs).floor, 0].max
        end
      end
    end
  end
end
