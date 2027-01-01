# frozen_string_literal: true

module Kobako
  module Bench
    # Judges one row by the counts the current version shares with the
    # previous. A count rising past THRESHOLD is a regression; a row whose
    # spread passes half of it is too unsteady to judge, and a side measured
    # loaded is not judged, as load drifts the counts too. Time never gates: a time that moved past
    # THRESHOLD while the counts held is noted instead.
    module Gate
      THRESHOLD = 0.10

      module_function

      # +"new"+, +"ungated"+, +"unstable"+, +"regression"+, or +"pass"+.
      # +gated+ is false on a platform without counts.
      def verdict(previous, current, gated:)
        return "new" if previous.nil?
        return "ungated" unless gated && counted?(previous, current) && [previous, current].none? { _1["loaded"] }
        return "unstable" if unsteady?(previous, current)

        regressed?(previous, current) ? "regression" : "pass"
      end

      def counted?(*sides) = sides.none? { |side| side["instructions"].nil? }

      def unsteady?(*sides) = sides.any? { |side| side["spread"] > THRESHOLD / 2 }

      # +nil+ too for a row reporting its own quantities, which is not
      # timed.
      def note(previous, current)
        return if previous.nil? || current["time"].nil?

        time_ratio = ratio(previous["time"], current["time"])
        "time moved #{format("%.2f", time_ratio)}x" unless time_ratio.between?(1 - THRESHOLD, 1 + THRESHOLD)
      end

      def regressed?(previous, current)
        %w[instructions allocations].any? { |key| ratio(previous[key], current[key]) > 1 + THRESHOLD }
      end

      # How many times +before+ +after+ is; a count rising from none is
      # infinitely more.
      def ratio(before, after)
        return after.zero? ? 1.0 : Float::INFINITY if before.zero?

        after.to_f / before
      end
    end
  end
end
