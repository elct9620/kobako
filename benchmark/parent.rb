# frozen_string_literal: true

require "json"
require "rbconfig"

require_relative "timing"

module Kobako
  module Bench
    # The process the references isolating a step by process fork and
    # spawn from: one loading only their work, never a Sandbox. A fork
    # copies its parent's page tables, so a worker grown by the rows before
    # would slow every fork it makes; from here, a child costs what a small
    # process's child costs, whatever ran before.
    #
    # It runs in a process of its own and stops when the process that
    # started it exits. A request names a module of Kobako::Bench, one of
    # its methods, and the arguments; the answer is what the call returned,
    # or the mean time of its calls when the request asks for a sample.
    class Parent
      PROGRAM = <<~RUBY.freeze
        require #{File.expand_path("parent", __dir__).inspect}
        Kobako::Bench::Parent.serve(IO.new(3), IO.new(4))
      RUBY

      # Another way of doing a row's work that runs in the shared Parent:
      # +call+ does it once and answers its value, +time+ answers the mean
      # seconds of its calls, warmed and sampled as a reference is.
      Work = Data.define(:target, :name, :arguments) do
        def call = Parent.instance.ask("call" => [target, name, *arguments])

        def time(steps)
          Parent.instance.ask("call" => [target, name, *arguments], "steps" => steps,
                              "warmup" => Measure::WARMUP, "duration" => Timing.run_duration)
        end

        def to_proc = ->(*) { call }
      end

      # The Parent this process started, starting it on first use.
      def self.instance
        @instance ||= new.tap { |parent| at_exit { parent.stop } }
      end

      # The reference work running Kobako::Bench::+target+.+name+ with
      # +arguments+ in the shared Parent.
      def self.work(target, name, *arguments) = Work.new(target.to_s, name.to_s, arguments)

      # Answer each request read from +requests+ on +replies+, until the
      # process that sent them closes its end.
      def self.serve(requests, replies)
        require_relative "isolation"
        require_relative "runaway"
        require_relative "timing"
        [requests, replies].each { |io| io.close_on_exec = true }
        while (line = requests.gets)
          replies.puts(JSON.generate(answer(JSON.parse(line))))
          replies.flush
        end
      end

      def self.answer(request)
        target, name, *arguments = request["call"]
        work = ->(*) { Bench.const_get(target).public_send(name, *arguments) }
        { "value" => request["steps"] ? mean_time(request, &work) : work.call }
      rescue StandardError => e
        { "error" => "#{e.class}: #{e.message}" }
      end

      # The mean seconds of +work+'s calls, warmed and sampled as +request+ asks.
      def self.mean_time(request, &work)
        Timing.run_duration = request["duration"]
        request["warmup"].times(&work)
        Timing.mean(Timing.sample(request["steps"], &work))
      end

      def initialize
        requests, @requests = IO.pipe
        @replies, replies = IO.pipe
        @pid = Process.spawn({ "RUBYOPT" => nil }, RbConfig.ruby, "-e", PROGRAM, 3 => requests, 4 => replies)
        [requests, replies].each(&:close)
      end

      # The value the Parent answers +request+ with, raising what it raised.
      def ask(request)
        @requests.puts(JSON.generate(request))
        @requests.flush
        reply = JSON.parse(@replies.gets || raise("the parent process exited"))
        raise "the parent process failed: #{reply["error"]}" if reply.key?("error")

        reply["value"]
      end

      # KILL, as the Parent keeps nothing that needs closing.
      def stop
        Process.kill(:KILL, @pid)
        Process.wait(@pid)
        [@requests, @replies].each(&:close)
      end
    end
  end
end
