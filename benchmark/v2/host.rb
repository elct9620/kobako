# frozen_string_literal: true

require_relative "rusage"

module Kobako
  module Bench
    module V2
      # What this process holds and spends, for a row whose step reports its
      # own quantities: the memory resident now, and the CPU time all its
      # threads have used. Both read without starting a process, as a fork
      # is refused while a run is in progress.
      module Host
        module_function

        # Bytes resident now: macOS answers through proc_pid_rusage, Linux in
        # /proc/self/status; +nil+ elsewhere.
        def resident_set_size
          Rusage.field(Rusage::RESIDENT_SIZE) || linux_resident_set_size
        end

        def cpu_time = Process.clock_gettime(Process::CLOCK_PROCESS_CPUTIME_ID)

        def linux_resident_set_size
          kib = File.read("/proc/self/status")[/^VmRSS:\s+(\d+) kB$/, 1]
          kib && (Integer(kib) * 1024)
        rescue SystemCallError
          nil
        end
      end
    end
  end
end
