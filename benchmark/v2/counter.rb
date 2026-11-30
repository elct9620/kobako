# frozen_string_literal: true

require_relative "rusage"

module Kobako
  module Bench
    module V2
      # The two counts the gate compares: instructions the whole process
      # retired, every thread included, and Ruby objects it allocated. Only
      # macOS answers the instruction count, through proc_pid_rusage, and only
      # on hardware whose counters it reads: a virtual machine without them
      # answers zero. Anywhere it gives no count the count is +nil+, and a run
      # there reports time alone.
      module Counter
        module_function

        # Instructions this process has retired so far, or +nil+ where the
        # machine gives no count. A running process has always retired some,
        # so a zero is a machine without counters, never a count.
        def instructions
          count = Rusage.field(Rusage::INSTRUCTIONS)
          count unless count.nil? || count.zero?
        end

        # Ruby objects this process has allocated so far.
        def allocations
          GC.stat(:total_allocated_objects)
        end
      end
    end
  end
end
