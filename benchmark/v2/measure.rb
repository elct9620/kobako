# frozen_string_literal: true

require_relative "counter"
require_relative "paired"
require_relative "segments"
require_relative "summary"

module Kobako
  module Bench
    module V2
      # One worker start's sample of a row, per step. A shared row is warmed,
      # then measured three times: for its time and its references' with the
      # GC on and nothing recorded, for its counts with the GC off, and for
      # its segments with every run recorded. A row alone is measured once,
      # cold, for its time and its references'. A row reporting quantities is
      # measured once, for the values its step and its references' work
      # answer.
      module Measure
        WARMUP = 3
        RECORDED_STEPS = 10
        # The counts of a row registered with instructions: false: none, so the
        # gate judges it by time alone.
        UNCOUNTED = { "instructions" => nil, "allocations" => nil }.freeze

        module_function

        def shared(row)
          stepper = stepper(row, 0)
          WARMUP.times { stepper.call }
          return reported(row, row.iterations) { stepper.call.first } if row.reports_quantities?
          return paired(row, stepper) if row.paired?

          timed(row, stepper)
        end

        def timed(row, stepper)
          {
            "time" => time(row.iterations) { stepper.call },
            **(row.instructions ? counts(row.iterations) { stepper.call } : UNCOUNTED),
            **observed(row)
          }
        end

        # A row's segments, and its references' time.
        def observed(row)
          { "segments" => segments(row),
            "references" => row.references.transform_values { |reference| reference(row, reference.work) } }
        end

        # A row measured against its minus step, the two called in turns: each
        # value is what the step adds per repeat, and the sample keeps both
        # sides per step.
        def paired(row, stepper)
          minus = stepper(row, 0, row.minus)
          WARMUP.times { minus.call }
          step, base = Paired.sides(row.iterations, [stepper, minus], counted: row.instructions)
          { **Paired.difference(step, base, row.per), "paired" => { "step" => step, "minus" => base }, **observed(row) }
        end

        def alone(row)
          return reported(row, 1) { stepper(row, 0).call.first } if row.reports_quantities?

          {
            "time" => time(1) { stepper(row, 0).call },
            "references" => row.references.transform_values { |reference| time(1, &reference.work) }
          }
        end

        # The values a quantity row's step answers over +steps+ calls of
        # +block+, and its references' work over as many, each read as the
        # row declares.
        def reported(row, steps, &block)
          {
            "quantities" => read(row, steps, &block),
            "references" => row.references.transform_values { |reference| read(row, steps, &reference.work) }
          }
        end

        def read(row, steps, &block)
          values = Array.new(steps) { block.call.transform_keys(&:to_s) }
          Summary.read(values, row.quantities)
        end

        # A callable running one step of +side+, the row's own or its minus
        # step, at sample rate +rate+ and answering the Execution with the
        # seconds its Sandbox took to build, 0 when the row reuses one.
        def stepper(row, rate, side = row)
          return -> { [side.step.call(side.sandbox.call(rate)), 0.0] } if row.alone?
          return -> { created(side, rate) } if row.fresh

          sandbox = side.sandbox.call(rate)
          -> { [side.step.call(sandbox), 0.0] }
        end

        def created(side, rate)
          start = now
          sandbox = side.sandbox.call(rate)
          create = now - start
          [side.step.call(sandbox), create]
        end

        # Seconds per call of +block+ over +steps+ calls; the block takes no
        # argument, so a reference lambda runs as written.
        def time(steps, &block)
          start = now
          steps.times { block.call }
          (now - start) / steps
        end

        def counts(steps, &block)
          GC.start
          GC.disable
          instructions = Counter.instructions
          allocations = Counter.allocations
          steps.times { block.call }
          { "instructions" => per(Counter.instructions, instructions, steps),
            "allocations" => per(Counter.allocations, allocations, steps) }
        ensure
          GC.enable
        end

        def per(after, before, steps) = after && before && ((after - before).to_f / steps)

        # +nil+ for a row whose step answers no single Execution, as one
        # running many at once does: its runs have no segments of one step.
        def segments(row)
          stepper = stepper(row, 1)
          samples = Array.new(RECORDED_STEPS) do
            execution, create = stepper.call
            return unless execution.is_a?(Kobako::Execution)

            segments = Segments.of(execution)
            row.fresh ? segments.merge("create" => create) : segments
          end
          samples.first.keys.to_h { |key| [key, samples.sum { |sample| sample[key] } / samples.size] }
        end

        def reference(row, work)
          WARMUP.times { work.call }
          time(row.iterations, &work)
        end

        def now = Process.clock_gettime(Process::CLOCK_MONOTONIC)
      end
    end
  end
end
