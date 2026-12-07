# frozen_string_literal: true

require "rbconfig"

require_relative "host"
require_relative "sessions"
require_relative "workloads"

module Kobako
  module Bench
    # The other ways to isolate an agent's step, run against the same
    # Code Mode step: a forked child and a spawned Ruby process, each
    # loading the same tools and running the same script in CRuby.
    module Isolation
      # A spawned process's program: the tools and the step, then a line
      # once the step is done, then an idle wait when asked to stay.
      PROGRAM = <<~RUBY.freeze
        require #{File.expand_path("workloads", __dir__).inspect}
        Kobako::Bench::Workloads.code_mode_in_cruby
        $stdout.puts("ready")
        $stdout.flush
        sleep if ARGV.first == "stay"
      RUBY
      # How many idle units are read for the memory each holds.
      IDLE = 5

      module_function

      # +count+ forked children, one per core by default, each running
      # +script+ in CRuby with its own key-value tool, all at once.
      def parallel_forks(script, count = Etc.nprocessors)
        pids = Array.new(count) do
          fork { Workloads.in_cruby(script, "KV::Store" => Workloads::KvStore.new) && exit!(0) }
        end
        pids.each { |pid| Process.wait(pid) }
      end

      # +callers+ forked children, each after one Code Mode step waiting on
      # a pipe as a session waits on a model: the memory each holds while it
      # waits, and the CPU time they use together per second of waiting.
      def waiting_forks(callers)
        ready, answer = Array.new(2) { IO.pipe }
        pids = Array.new(callers) { fork { wait_for_answer(ready, answer) } }
        callers.times { ready.first.gets }
        { "footprint" => footprint(pids), "cpu" => waiting_cpu(pids) }
      ensure
        release(pids, answer) if pids
        [ready, answer].flatten.each(&:close)
      end

      # Answer every child of +pids+ on +answer+, then reap it.
      def release(pids, answer)
        answer.last.syswrite("." * pids.size)
        pids.each { |pid| Process.wait(pid) }
      end

      # The CPU time +pids+ use together per second of a window of waiting,
      # each read from outside as a waiting session's process is read, so
      # no child is woken to report it; +nil+ where it cannot be read.
      def waiting_cpu(pids)
        before = pids.map { |pid| Host.cpu_time(pid) }
        return if before.include?(nil)

        sleep(Sessions::WINDOW)
        (pids.sum { |pid| Host.cpu_time(pid) } - before.sum) / Sessions::WINDOW
      end

      # A waiting child's life: one step, a line once ready, then a wait
      # for its answer. Each child reads one byte, so no child takes
      # another's answer.
      def wait_for_answer(ready, answer)
        Workloads.code_mode_in_cruby
        ready.last.puts("ready")
        ready.last.flush
        answer.first.sysread(1)
        exit!(0)
      end

      # One step in a forked child, from its fork to its reaping.
      def fork_step = Process.wait(fork { Workloads.code_mode_in_cruby && exit!(0) })

      # One step in a newly spawned Ruby process, from its spawn to its
      # exit, with the step's environment free of Bundler.
      def spawn_step = Process.wait(spawned(File::NULL))

      # The memory each of IDLE forked children holds once it has run a
      # step and gone idle.
      def idle_forks
        idle do |writer|
          fork do
            Workloads.code_mode_in_cruby
            writer.puts("ready")
            sleep
          end
        end
      end

      # The same for IDLE spawned Ruby processes.
      def idle_spawns = idle { |writer| spawned(writer, "stay") }

      # The mean memory each process of +pids+ holds of its own.
      def footprint(pids) = pids.sum { |pid| Host.footprint(pid) }.to_f / pids.size

      def spawned(out, *)
        spawn({ "RUBYOPT" => nil }, RbConfig.ruby, "-e", PROGRAM, *, out: out)
      end

      # Start IDLE units with +start+, each writing a line to the pipe once
      # its step is done, then read the physical footprint each holds.
      def idle(&start)
        reader, writer = IO.pipe
        pids = Array.new(IDLE) { start.call(writer) }
        IDLE.times { reader.gets }
        { "footprint" => footprint(pids) }
      ensure
        pids&.each { |pid| Process.kill(:KILL, pid) && Process.wait(pid) }
        [reader, writer].each { |io| io&.close }
      end
    end
  end
end
