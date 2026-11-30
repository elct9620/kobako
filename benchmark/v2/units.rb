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

        # +value+ as +unit+ shows it, +:seconds+ or +:bytes+.
        def show(value, unit)
          steps = unit == :bytes ? BYTES : SECONDS
          scale, name = steps.find { |step, _| value.abs >= step } || steps.last
          "#{figures(value / scale)} #{name}"
        end

        # +value+ to +count+ significant figures.
        def figures(value, count = 3)
          return "0" if value.zero?

          decimals = [count - 1 - Math.log10(value.abs).floor, 0].max
          format("%.#{decimals}f", value.round(decimals))
        end
      end
    end
  end
end
