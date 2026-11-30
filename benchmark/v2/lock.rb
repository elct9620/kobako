# frozen_string_literal: true

require "fileutils"

module Kobako
  module Bench
    module V2
      # Marks a benchmark session in progress by writing +PATH+ with the
      # running process's pid and start time, so the Stop-hook gate defers its
      # CPU-heavy work while measurements are live rather than contend for
      # cores and skew the numbers. The start time beside the pid tells a
      # leaked lock — a session killed before its +ensure+ ran — apart from a
      # live one when the pid is reused.
      module Lock
        PATH = File.expand_path("../../tmp/.bench.lock", __dir__)

        module_function

        # Hold the lock for the duration of the block, removing it on the way
        # out, even on error.
        def hold(path = PATH)
          write(path)
          begin
            yield
          ensure
            File.delete(path) if held_by_us?(path)
          end
        end

        # Write the pid and the process start time as two lines — the shape
        # the Stop-hook guard reads back to check liveness.
        def write(path = PATH)
          FileUtils.mkdir_p(File.dirname(path))
          File.write(path, "#{Process.pid}\n#{process_start}\n")
        end

        # True when +path+ exists and its pid line names this process, so
        # +hold+ only ever removes a lock it wrote itself.
        def held_by_us?(path = PATH)
          File.exist?(path) && File.read(path).lines.first&.strip == Process.pid.to_s
        end

        # The process start time exactly as +ps+ reports it, matched verbatim
        # by the guard's own +ps -o lstart=+ so a reused pid fails the check;
        # "" on a host whose +ps+ reports none, such as Windows.
        def process_start
          IO.popen(["ps", "-p", Process.pid.to_s, "-o", "lstart="], err: File::NULL, &:read).strip
        rescue Errno::ENOENT
          ""
        end
      end
    end
  end
end
