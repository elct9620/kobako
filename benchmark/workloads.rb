# frozen_string_literal: true

module Kobako
  module Bench
    # The work the rows share, shaped after an agent's Code Mode: tools
    # bound on the Sandbox as Services, answering fixed content without
    # the network so every run repeats, and one step's script calling them.
    # Rows outside the headline, which vary one part of a step, build on
    # the same pieces.
    module Workloads
      # The key-value tool: a Hash in memory.
      class KvStore
        def initialize
          @store = {}
        end

        def get(key) = @store[key.to_s]

        def set(key, value)
          @store[key.to_s] = value
        end

        def keys = @store.keys

        # Hand each of the first +count+ keys to the caller's block, as a
        # tool going through its records does.
        def each_key(count, &block)
          keys.first(count).each(&block)
          nil
        end
      end

      # A record a tool hands back as an object rather than as data, which
      # the guest holds as a Handle.
      User = Struct.new(:name)

      # The user lookup tool, answering a User for any name.
      class Users
        def find(name) = User.new(name)
      end

      # The fetch tool: every URL answers the same 4 KiB page.
      class WebFetch
        PAGE = ("kobako sandbox benchmark page\n" * 142)[0, 4096].freeze

        def get(url) = { "status" => 200, "url" => url, "body" => PAGE }
      end

      # A model the guest asks, which answers only when the host releases
      # it, as an agent's session waits on an LLM. The host learns when
      # each caller has arrived, so it measures them all waiting. A caller
      # that never arrives fails the wait rather than hanging it.
      class Model
        # How long the host waits for every caller to arrive.
        ARRIVAL = 30

        def initialize(arrival: ARRIVAL)
          @arrival = arrival
          @arrived = Queue.new
          @answers = Queue.new
        end

        def complete(_prompt)
          @arrived << true
          @answers.pop
        end

        def await(callers)
          deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + @arrival
          callers.times do |arrived|
            left = deadline - Process.clock_gettime(Process::CLOCK_MONOTONIC)
            next if left.positive? && @arrived.pop(timeout: left)

            raise "#{arrived} of #{callers} callers reached the model in #{@arrival}s; " \
                  "a run waiting for a guest thread never arrives, so carry them all at once"
          end
        end

        def release(callers) = callers.times { @answers << "done" }
      end

      # One Code Mode step, four tool calls: fetch two pages, keep their word
      # count, read it back, and answer a Hash summarising the pages.
      CODE_MODE_STEP = <<~RUBY
        urls = ["https://docs.example.com/a", "https://docs.example.com/b"]
        pages = urls.map { |url| WebFetch::Client.get(url) }

        notes = pages.map do |page|
          words = page["body"].split(" ")
          {
            "url" => page["url"],
            "status" => page["status"],
            "words" => words.size,
            "top" => words.uniq.first(3)
          }
        end

        KV::Store.set("words", notes.inject(0) { |sum, note| sum + note["words"] })
        total = KV::Store.get("words")

        {
          "pages" => notes.size,
          "words" => total,
          "ok" => notes.all? { |note| note["status"] == 200 },
          "notes" => notes
        }
      RUBY

      # A string-bound script: split a page into lines, reshape each, and
      # join them back.
      STRINGS = <<~RUBY
        page = "kobako sandbox benchmark page\\n" * 200
        page.split("\\n").map { |line| line.upcase.reverse + line.size.to_s }.join(",").size
      RUBY

      # A script answering a Hash of a thousand small entries.
      RECORDS = <<~'RUBY'
        records = {}
        1000.times { |i| records["k#{i}"] = i }
        records
      RUBY

      module_function

      # A Sandbox at sample rate +rate+ with the tools bound, +store+ the
      # key-value tool's records, a workspace mounted, and an API network
      # entry, as an agent's host builds one; +options+ are the Sandbox's
      # others, such as +gvl+.
      def code_mode_sandbox(rate, store: KvStore.new, **options)
        Kobako::Sandbox.new(sample_rate: rate, **options)
                       .bind("KV::Store", store)
                       .bind("WebFetch::Client", WebFetch.new)
                       .mount("/workspace", Kobako::Filesystem::Tmpfs.new)
                       .egress(:api) { |net| net.endpoint("api.example.com", port: 443) }
      end

      # Run the step on +sandbox+, granting this invocation its own
      # writable workspace and the API, and answer the Execution.
      def code_mode_step(sandbox) = code_mode_eval(sandbox, CODE_MODE_STEP)

      # Run +script+ on +sandbox+ under the grants a Code Mode step's
      # invocation is given, and answer the Execution.
      def code_mode_eval(sandbox, script)
        sandbox.eval(script) do |ctx|
          ctx.mount("/workspace", Kobako::Filesystem::Tmpfs.new, access: :read_write)
          ctx.egress(:api) { |net| net.endpoint("api.example.com", port: 443) }
        end
      end

      # The same step's script run by CRuby itself.
      def code_mode_in_cruby
        in_cruby(CODE_MODE_STEP, "KV::Store" => KvStore.new, "WebFetch::Client" => WebFetch.new)
      end

      # A reference running +script+ in CRuby, less an empty script, read by
      # the method a row with a minus step is read by; +title+ names it. With
      # +stdout+, both write to a StringIO, as a guest's output is captured.
      def cruby(script, title, tools = {}, stdout: false)
        run = ->(code) { in_cruby(code, tools) }
        run = ->(code) { with_captured_stdout { in_cruby(code, tools) } } if stdout
        { title:, work: -> { run.call(script) }, minus: -> { run.call("nil") } }
      end

      # Run the block with $stdout a StringIO, restored after.
      def with_captured_stdout
        out = $stdout
        $stdout = StringIO.new
        yield
      ensure
        $stdout = out
      end

      # +script+ run by CRuby itself, +tools+ plain objects under the paths
      # the guest calls them by, such as "KV::Store".
      def in_cruby(script, tools)
        scope = Module.new
        tools.each do |path, tool|
          *namespaces, name = path.split("::")
          owner = namespaces.reduce(scope) do |mod, part|
            mod.const_defined?(part, false) ? mod.const_get(part) : mod.const_set(part, Module.new)
          end
          owner.const_set(name, tool)
        end
        scope.module_eval(script)
      end
    end
  end
end
