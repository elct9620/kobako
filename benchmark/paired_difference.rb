# frozen_string_literal: true

require_relative "counter"
require_relative "timing"

module Kobako
  module Bench
    # What a step adds to its minus step, measured as a paired difference:
    # the two are called in turns, one step each, so every drift of the
    # process — its GC phase, the allocator, the CPU's clock — falls on both
    # alike and leaves their difference. Each worker start answers one such
    # difference, so the spread across starts is the difference's own.
    module PairedDifference
      TIME = -> { { "time" => Process.clock_gettime(Process::CLOCK_MONOTONIC) } }
      COUNTS = -> { { "instructions" => Counter.instructions, "allocations" => Counter.allocations } }

      module_function

      # Each of +steppers+' values per step over +steps+ turns: their time,
      # then, when +counted+, their counts with the GC off.
      def sides(steps, steppers, counted:)
        times = in_turns(steps, steppers, TIME, Timing.run_duration)
        return times.map { |side| side.merge("instructions" => nil, "allocations" => nil) } unless counted

        times.zip(counts(steps, steppers)).map { |time, count| time.merge(count) }
      end

      def counts(steps, steppers)
        GC.start
        GC.disable
        in_turns(steps, steppers, COUNTS)
      ensure
        GC.enable
      end

      # The mean of what +read+ moves by across one call of each of
      # +steppers+, called in turns +steps+ times at least and for
      # +duration+ seconds, an even number of turns; a value +read+ cannot
      # give is +nil+. Every other turn runs them the other way round, as
      # ABBA, so a drift growing steadily falls on each alike.
      def in_turns(steps, steppers, read, duration = 0)
        totals = steppers.map { nil }
        pairs = steppers.each_with_index.to_a
        count = turns(steps, duration) do |turn|
          (turn.odd? ? pairs.reverse : pairs).each do |stepper, index|
            totals[index] = add(totals[index], once(stepper, read))
          end
        end
        totals.map { |total| per(total, count) }
      end

      # Yield each turn number, +steps+ turns at least, for +duration+
      # seconds, and an even count so each side runs first as often; answer
      # how many turns ran.
      def turns(steps, duration)
        start = Timing.now
        turn = 0
        while turn < steps || turn.odd? || Timing.now - start < duration
          yield turn
          turn += 1
        end
        turn
      end

      def per(total, steps) = total.transform_values { |value| value && (value.to_f / steps) }

      # What +read+ moves by across one call of +stepper+.
      def once(stepper, read)
        before = read.call
        stepper.call
        delta(before, read.call)
      end

      def delta(before, after) = after.to_h { |key, value| [key, value && before[key] && (value - before[key])] }

      def add(total, delta)
        return delta if total.nil?

        total.to_h { |key, value| [key, value && delta[key] && (value + delta[key])] }
      end

      # What +step+ adds to +minus+ per repeat, over +per+ repeats.
      def difference(step, minus, per)
        step.to_h { |key, value| [key, value && minus[key] && ((value - minus[key]) / per)] }
      end
    end
  end
end
