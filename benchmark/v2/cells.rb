# frozen_string_literal: true

require_relative "units"

module Kobako
  module Bench
    module V2
      # The cells one row of a result table reads as: its current value, how
      # many times each reference that is, and what it is over the previous
      # release's. A timed row shows its time; a row reporting quantities
      # shows each, and one read at its largest is never compared.
      module Cells
        module_function

        # +row+ is the registered Row, +result+ the row's entry in a result.
        def of(row, result)
          [row.title, value(row, result["current"]), against(row, result), previous(row, result)]
        end

        def value(row, side)
          return Units.show(side["time"], :seconds) unless row.reports_quantities?

          row.quantities.map { |name, quantity| "#{Units.show(side["quantities"][name], quantity.unit)} #{name}" }
             .join(", ")
        end

        def against(row, result)
          ratios = result["references"].flat_map do |name, reference|
            next "#{times(result["current"]["time"], reference)} #{name}" unless row.reports_quantities?

            row.quantities.keys.map do |quantity|
              "#{times(result["current"]["quantities"][quantity], reference[quantity])} #{name} #{quantity}"
            end
          end
          ratios.empty? ? "—" : ratios.join(", ")
        end

        def previous(row, result)
          return "new" if result["previous"].nil?
          return "unstable" if result["gate"] == "unstable"
          return times(result["current"]["time"], result["previous"]["time"]) unless row.reports_quantities?

          row.quantities.map { |name, quantity| previous_quantity(name, quantity, result) }.join(", ")
        end

        def previous_quantity(name, quantity, result)
          return "upper bound" if quantity.reading == :max

          "#{times(result["current"]["quantities"][name], result["previous"]["quantities"][name])} #{name}"
        end

        # How many times +reference+ +value+ is, to two significant figures;
        # a dash when either is unread or the reference is zero.
        def times(value, reference)
          return "—" if value.nil? || reference.nil? || reference.zero?

          "#{Units.figures(value / reference, 2)}×"
        end
      end
    end
  end
end
