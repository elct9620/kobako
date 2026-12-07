# frozen_string_literal: true

module Kobako
  module Bench
    # A process's rusage_info_v4 as macOS's proc_pid_rusage answers it,
    # read one field at a time. Elsewhere, and where the call fails, every
    # field is +nil+.
    module Rusage
      # The flavor and its size in bytes, as <sys/resource.h> lays the struct
      # out, with the byte offset of each field read.
      FLAVOR = 4
      SIZE = 304
      USER_TIME = 16
      SYSTEM_TIME = 24
      PHYS_FOOTPRINT = 72
      INSTRUCTIONS = 248

      module_function

      # The unsigned 64-bit field at byte +offset+ of process +pid+'s
      # usage, or +nil+.
      def field(offset, pid = Process.pid)
        return unless proc_pid_rusage

        buffer = Fiddle::Pointer.malloc(SIZE, Fiddle::RUBY_FREE)
        return unless proc_pid_rusage.call(pid, FLAVOR, buffer).zero?

        buffer[offset, 8].unpack1("Q")
      end

      # Seconds of CPU time process +pid+ has used, user and system, or
      # +nil+. The struct counts them in Mach absolute time units.
      def cpu_time(pid)
        ticks = [USER_TIME, SYSTEM_TIME].map { |offset| field(offset, pid) }
        ticks.sum * timebase / 1e9 unless ticks.include?(nil)
      end

      # Nanoseconds per Mach absolute time unit.
      def timebase
        @timebase ||= begin
          info = Fiddle::Pointer.malloc(8, Fiddle::RUBY_FREE)
          Fiddle::Function.new(Fiddle.dlopen(nil)["mach_timebase_info"], [Fiddle::TYPE_VOIDP], Fiddle::TYPE_INT)
                          .call(info)
          numer, denom = info[0, 8].unpack("LL")
          numer.to_f / denom
        end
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
