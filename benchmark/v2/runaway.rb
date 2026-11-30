# frozen_string_literal: true

require_relative "summary"
require_relative "workloads"

module Kobako
  module Bench
    module V2
      # A script that will not stop: how soon kobako stops it, and how much
      # it slows a neighbour meanwhile.
      module Runaway
        # The deadline a runaway loop runs into, and the memory cap a bomb
        # grows into.
        TIMEOUT = 0.05
        MEMORY_LIMIT = 8 * 1024 * 1024
        # The neighbour's steps while one loop runs, and how long that loop
        # may run, longer than the steps take.
        NEIGHBOUR_STEPS = 20
        NEIGHBOUR_TIMEOUT = 0.5

        module_function

        # How long past its timeout a loop on +sandbox+ ran before it
        # stopped, less what a run that does nothing takes.
        def overshoot(sandbox)
          empty = elapsed { sandbox.eval("nil") }
          { "overshoot" => elapsed { stopped(Kobako::TimeoutError) { sandbox.eval("loop {}") } } - TIMEOUT - empty }
        end

        # How long a script growing without end on +sandbox+ ran before its
        # memory cap stopped it.
        def bomb(sandbox)
          { "stop" => elapsed { stopped(Kobako::MemoryLimitError) { sandbox.eval('a = []; loop { a << "x" * 65_536 }') } } }
        end

        # A plain-Ruby child spinning forever, killed: the time from the
        # signal to its reaping.
        def kill
          pid = fork do
            loop do
              # spin until killed
            end
          end
          { "overshoot" => elapsed { Process.kill(:KILL, pid) && Process.wait(pid) } }
        end

        # The median time of a Code Mode step on +neighbour+, while a loop
        # runs on +sandbox+ when one is given.
        def neighbour(neighbour, sandbox = nil)
          runaway = sandbox && Thread.new { stopped(Kobako::TimeoutError) { sandbox.eval("loop {}") } }
          sleep(0.01) if runaway
          steps = Array.new(NEIGHBOUR_STEPS) { elapsed { Workloads.code_mode_step(neighbour) } }
          { "step" => Summary.median(steps) }
        ensure
          runaway&.join
        end

        # Run +block+, which must raise +error+: a script that kept running
        # fails the row instead of reading as fast.
        def stopped(error)
          yield
          raise "the runaway script was never stopped"
        rescue error
          nil
        end

        def elapsed
          start = Process.clock_gettime(Process::CLOCK_MONOTONIC)
          yield
          Process.clock_gettime(Process::CLOCK_MONOTONIC) - start
        end
      end
    end
  end
end
