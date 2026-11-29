# frozen_string_literal: true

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
        # The rusage_info_v4 flavor, its size in bytes, and the byte offset of
        # +ri_instructions+, as <sys/resource.h> lays the struct out.
        RUSAGE_INFO_V4 = 4
        RUSAGE_INFO_V4_SIZE = 304
        RI_INSTRUCTIONS_OFFSET = 248

        module_function

        # Instructions this process has retired so far, or +nil+ where the
        # machine gives no count. A running process has always retired some,
        # so a zero is a machine without counters, never a count.
        def instructions
          return unless proc_pid_rusage

          buffer = Fiddle::Pointer.malloc(RUSAGE_INFO_V4_SIZE, Fiddle::RUBY_FREE)
          return unless proc_pid_rusage.call(Process.pid, RUSAGE_INFO_V4, buffer).zero?

          count = buffer[RI_INSTRUCTIONS_OFFSET, 8].unpack1("Q")
          count unless count.zero?
        end

        # Ruby objects this process has allocated so far.
        def allocations
          GC.stat(:total_allocated_objects)
        end

        def proc_pid_rusage
          return @proc_pid_rusage if defined?(@proc_pid_rusage)

          @proc_pid_rusage = load_proc_pid_rusage
        end

        def load_proc_pid_rusage
          return unless RUBY_PLATFORM.include?("darwin")

          require "fiddle"
          Fiddle::Function.new(Fiddle.dlopen(nil)["proc_pid_rusage"],
                               [Fiddle::TYPE_INT, Fiddle::TYPE_INT, Fiddle::TYPE_VOIDP], Fiddle::TYPE_INT)
        end
      end
    end
  end
end
