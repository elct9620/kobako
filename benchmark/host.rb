# frozen_string_literal: true

require_relative "rusage"

module Kobako
  module Bench
    # What a process holds and spends, for a row whose step reports its own
    # quantities: the memory it holds of its own, and the CPU time all its
    # threads have used. Both read without starting a process, as a fork
    # is refused while a run is in progress.
    module Host
      module_function

      # Bytes of memory process +pid+ holds as its own, leaving out what it
      # shares with others, as a fork's untouched pages and a library's
      # code: macOS's physical footprint, Linux's private dirty memory;
      # +nil+ elsewhere.
      def footprint(pid = Process.pid)
        Rusage.field(Rusage::PHYS_FOOTPRINT, pid) || linux_private_dirty(pid)
      end

      # Seconds of CPU time this process has used, or process +pid+ read
      # from outside, so a process waiting is not woken to answer: macOS's
      # rusage, Linux's scheduler statistics; +nil+ elsewhere.
      def cpu_time(pid = nil)
        return Process.clock_gettime(Process::CLOCK_PROCESS_CPUTIME_ID) if pid.nil?

        Rusage.cpu_time(pid) || linux_runtime(pid)
      end

      # The time /proc/<pid>/schedstat counts on the CPU, in seconds.
      def linux_runtime(pid)
        Integer(File.read("/proc/#{pid}/schedstat").split.first) / 1e9
      rescue SystemCallError
        nil
      end

      # The pages /proc/<pid>/smaps_rollup counts as written and mapped by
      # this process alone, in bytes, so a page a fork still shares with its
      # parent is left out as macOS leaves it out. It walks the page tables
      # as it is read, where /proc/<pid>/status reads counters a write may
      # not have reached yet.
      def linux_private_dirty(pid)
        kib = File.read("/proc/#{pid}/smaps_rollup")[/^Private_Dirty:\s+(\d+) kB$/, 1]
        kib && (Integer(kib) * 1024)
      rescue SystemCallError
        nil
      end
    end
  end
end
