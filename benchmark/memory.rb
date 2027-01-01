# frozen_string_literal: true

require_relative "host"
require_relative "workloads"

module Kobako
  module Bench
    # The memory a process holds of its own as it uses kobako: what its
    # first Sandbox adds, how much more it holds after many steps on one
    # Sandbox, and what it holds while a large result is kept. Each is read
    # in a worker of its own, as memory a warmed worker freed would be
    # reused.
    module Memory
      module_function

      # What the first Sandbox and its first step add to a process that has
      # loaded kobako and built none.
      def first_sandbox
        GC.start
        before = Host.footprint
        sandbox = Workloads.code_mode_sandbox(0)
        Workloads.code_mode_step(sandbox)
        GC.start
        { "footprint" => Host.footprint - before }
      end

      # What a process holds more after +steps+ Code Mode steps on one
      # Sandbox than after its first hundred.
      def growth(steps)
        sandbox = Workloads.code_mode_sandbox(0)
        100.times { Workloads.code_mode_step(sandbox) }
        GC.start
        before = Host.footprint
        steps.times { Workloads.code_mode_step(sandbox) }
        GC.start
        { "footprint" => Host.footprint - before }
      end

      # What a process holds more after a run that answered a String of
      # +bytes+, while it keeps that result: the guest's memory the run grew
      # included. The bytes vary, so a system that compresses memory, as
      # macOS does, keeps them at their size.
      def result(bytes)
        sandbox = Workloads.code_mode_sandbox(0)
        Workloads.code_mode_eval(sandbox, "nil")
        GC.start
        before = Host.footprint
        value = Workloads.code_mode_eval(sandbox, varied_string(bytes)).value
        raise "the result held #{value.bytesize} bytes, not #{bytes}" unless value.bytesize == bytes

        { "footprint" => Host.footprint - before }
      end

      # A guest script answering +bytes+ printable bytes from a linear
      # congruential generator, written in place into a String made at its
      # full size, so it stays within the guest's 1 MiB String limit.
      def varied_string(bytes)
        "n = #{bytes}; out = \"a\" * n; x = 1; i = 0\n" \
          "while i < n\n  x = (x * 1103515245 + 12345) & 0x7fffffff\n  " \
          "out.setbyte(i, ((x >> 16) % 94) + 33)\n  i += 1\nend\n" \
          "out"
      end
    end
  end
end
