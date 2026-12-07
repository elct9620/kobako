# frozen_string_literal: true

require "json"

require_relative "workloads"

module Kobako
  module Bench
    # The work the feature rows run: Sandboxes reaching one part of
    # kobako's surface each, and the scripts that exercise it, which CRuby
    # runs too where it can.
    module Features
      # A line an agent's script prints.
      LINE = "step 3: fetched 2 pages, 1204 words"
      # An error raised and rescued twenty times.
      RESCUE = '20.times { begin; raise ArgumentError, "bad input"; rescue ArgumentError => e; e.message; end }'
      # A pattern pulled from a line twenty times.
      # A line written to stdout a hundred times.
      PUTS = "100.times { puts #{LINE.inspect} }".freeze
      MATCH = '20.times { "order 12345 shipped on 2026-12-07" =~ /(\d+) shipped/ }'
      # A small document generated, and parsed, twenty times.
      DOCUMENT = { "id" => 42, "title" => "Order shipped", "tags" => %w[order shipping], "total" => 12.5,
                   "done" => true }.freeze
      GENERATE = "doc = #{DOCUMENT.inspect}; 20.times { JSON.generate(doc) }".freeze
      PARSE = "text = #{JSON.generate(DOCUMENT).inspect}; 20.times { JSON.parse(text) }".freeze
      # The preloaded entry point, called on a page's text.
      COUNT = "Count = ->(text) { text.split(' ').size }"

      module_function

      # A Sandbox at sample rate +rate+ with the counting entry point
      # preloaded.
      def counting_sandbox(rate)
        Kobako::Sandbox.new(sample_rate: rate).preload(code: COUNT, name: :Count)
      end

      # A Sandbox with +count+ constant snippets preloaded beside an entry
      # point that does nothing.
      def snippet_sandbox(rate, count)
        sandbox = Kobako::Sandbox.new(sample_rate: rate).preload(code: "Noop = -> {}", name: :Noop)
        count.times { |index| sandbox.preload(code: "Snippet#{index} = #{index}", name: :"Snippet#{index}") }
        sandbox
      end

      # A Sandbox on the full variant Guest Binary, which adds Regexp and
      # JSON, built beside the default one.
      def full_sandbox(rate)
        Kobako::Sandbox.new(sample_rate: rate,
                            wasm_path: File.join(File.dirname(Kobako::Runtime.default_path), "kobako+full.wasm"))
      end

      # A step whose script raises, rescued by the host as it would report
      # the failure to the agent.
      def failing_step(sandbox)
        Workloads.code_mode_eval(sandbox, 'raise ArgumentError, "bad input"')
      rescue Kobako::SandboxError => e
        e
      end
    end
  end
end
