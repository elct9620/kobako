# frozen_string_literal: true

require "etc"

module Kobako
  module Bench
    module V2
      # The machine a session ran on. The counts and the ratios hold only for
      # the CPU, the OS, and the Ruby that produced them, so results whose
      # fingerprints differ are never compared.
      module Fingerprint
        module_function

        def collect
          {
            "cpu" => cpu,
            "cores" => Etc.nprocessors,
            "os" => "#{Etc.uname[:sysname]} #{Etc.uname[:release]}",
            "ruby" => RUBY_DESCRIPTION
          }
        end

        def cpu
          return IO.popen(%w[sysctl -n machdep.cpu.brand_string], &:read).strip if RUBY_PLATFORM.include?("darwin")

          File.read("/proc/cpuinfo")[/^model name\s*:\s*(.+)$/, 1] || Etc.uname[:machine]
        rescue SystemCallError
          Etc.uname[:machine]
        end

        # The one-minute load average, or +nil+ where neither /proc nor
        # sysctl answers.
        def load_average
          return File.read("/proc/loadavg").split.first.to_f if File.readable?("/proc/loadavg")

          IO.popen(%w[sysctl -n vm.loadavg], &:read)[/[\d.]+/]&.to_f
        rescue SystemCallError
          nil
        end
      end
    end
  end
end
