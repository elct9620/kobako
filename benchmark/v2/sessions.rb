# frozen_string_literal: true

require "etc"

require_relative "host"
require_relative "workloads"

module Kobako
  module Bench
    module V2
      # Many sessions in one process: how much each holds while it waits on a
      # model, and how far running many at once scales.
      module Sessions
        # How long the CPU is read while every session waits.
        WINDOW = 0.5
        # A compute-bound script, and one spent calling a tool.
        COMPUTE = "total = 0; 20_000.times { |i| total += i * i }; total"
        TOOL_CALLS = '20.times { |i| KV::Store.set("k", i) }; KV::Store.get("k")'

        module_function

        # What +callers+ sessions hold while each waits on +model+, every one
        # started on its own Thread by +ask+: the resident memory each adds,
        # +nil+ where the platform gives none, and the CPU they spend per
        # second of waiting.
        def waiting(model, callers, &ask)
          GC.start
          before = Host.resident_set_size
          threads = Array.new(callers) { Thread.new(&ask) }
          model.await(callers)
          resident = before && ((Host.resident_set_size - before).to_f / callers)
          { "resident" => resident, "cpu" => cpu_while_waiting }
        ensure
          model.release(callers)
          threads&.each(&:join)
        end

        def cpu_while_waiting
          before = Host.cpu_time
          sleep(WINDOW)
          (Host.cpu_time - before) / WINDOW
        end

        # A Sandbox whose guest asks the model, warmed so its first run's
        # setup is not counted as waiting.
        def model_sandbox(model)
          Kobako::Sandbox.new(sample_rate: 0).bind("LLM::Model", model).tap { |sandbox| sandbox.eval("nil") }
        end

        # One Sandbox per core, each with the key-value tool, in +gvl+ mode.
        def per_core(gvl)
          Array.new(Etc.nprocessors) do
            Kobako::Sandbox.new(sample_rate: 0, gvl: gvl).bind("KV::Store", Workloads::KvStore.new)
          end
        end

        # Run +script+ once on each of +sandboxes+, all at once, one Thread
        # each.
        def at_once(sandboxes, script)
          sandboxes.map { |sandbox| Thread.new { sandbox.eval(script) } }.each(&:join)
        end

        # The same runs one after another on a single Thread.
        def one_by_one(sandboxes, script) = sandboxes.each { |sandbox| sandbox.eval(script) }
      end
    end
  end
end
