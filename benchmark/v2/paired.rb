# frozen_string_literal: true

require_relative "counter"

module Kobako
  module Bench
    module V2
      # What a step adds to its minus step, measured as a paired difference:
      # the two are called in turns, one step each, so every drift of the
      # process — its GC phase, the allocator, the CPU's clock — falls on both
      # alike and leaves their difference. Each worker start answers one such
      # difference, so the spread across starts is the difference's own.
      module Paired
        TIME = -> { { "time" => Process.clock_gettime(Process::CLOCK_MONOTONIC) } }
        COUNTS = -> { { "instructions" => Counter.instructions, "allocations" => Counter.allocations } }

        module_function

        # Each of +steppers+' values per step over +steps+ turns: their time,
        # then, when +counted+, their counts with the GC off.
        def sides(steps, steppers, counted:)
          times = in_turns(steps, steppers, TIME)
          return times.map { |side| side.merge("instructions" => nil, "allocations" => nil) } unless counted

          times.zip(counted(steps, steppers)).map { |time, counts| time.merge(counts) }
        end

        def counted(steps, steppers)
          GC.start
          GC.disable
          in_turns(steps, steppers, COUNTS)
        ensure
          GC.enable
        end

        # The mean of what +read+ moves by across one call of each of
        # +steppers+, called in turns +steps+ times; a value +read+ cannot
        # give is +nil+. Every other turn runs them the other way round, as
        # ABBA, so a drift growing steadily falls on each alike.
        def in_turns(steps, steppers, read)
          totals = steppers.map { nil }
          indexed = steppers.each_with_index.to_a
          steps.times do |turn|
            (turn.odd? ? indexed.reverse : indexed).each do |stepper, index|
              totals[index] = add(totals[index], once(stepper, read))
            end
          end
          totals.map { |total| per(total, steps) }
        end

        def per(total, steps) = total.transform_values { |value| value && (value.to_f / steps) }

        # What +read+ moves by across one call of +stepper+.
        def once(stepper, read)
          before = read.call
          stepper.call
          moved(before, read.call)
        end

        def moved(before, after) = after.to_h { |key, value| [key, value && before[key] && (value - before[key])] }

        def add(total, moved)
          return moved if total.nil?

          total.to_h { |key, value| [key, value && moved[key] && (value + moved[key])] }
        end

        # What +step+ adds to +minus+ per repeat, over +per+ repeats.
        def difference(step, minus, per)
          step.to_h { |key, value| [key, value && minus[key] && ((value - minus[key]) / per)] }
        end
      end
    end
  end
end
