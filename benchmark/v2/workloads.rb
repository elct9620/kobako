# frozen_string_literal: true

module Kobako
  module Bench
    module V2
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
        end

        # The fetch tool: every URL answers the same 4 KiB page.
        class WebFetch
          PAGE = ("kobako sandbox benchmark page\n" * 142)[0, 4096].freeze

          def get(url) = { "status" => 200, "url" => url, "body" => PAGE }
        end

        # A tool that blocks on the host for +seconds+, as waiting on a model
        # or on I/O does.
        class Slow
          def wait(seconds)
            sleep(seconds)
            seconds
          end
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

        module_function

        # A Sandbox at sample rate +rate+ with the tools bound, a workspace
        # mounted, and an API network entry, as an agent's host builds one.
        def code_mode_sandbox(rate)
          Kobako::Sandbox.new(sample_rate: rate)
                         .bind("KV::Store", KvStore.new)
                         .bind("WebFetch::Client", WebFetch.new)
                         .mount("/workspace", Kobako::Filesystem::Tmpfs.new)
                         .network(:api) { |net| net.endpoint("api.example.com", port: 443) }
        end

        # Run the step on +sandbox+, granting this invocation its own
        # writable workspace and the API, and answer the Execution.
        def code_mode_step(sandbox)
          sandbox.eval(CODE_MODE_STEP) do |ctx|
            ctx.mount("/workspace", Kobako::Filesystem::Tmpfs.new, access: :read_write)
            ctx.network(:api) { |net| net.endpoint("api.example.com", port: 443) }
          end
        end

        # The same step's script run by CRuby itself, the tools plain objects
        # under the names the guest calls.
        def code_mode_in_cruby
          scope = Module.new
          scope.const_set(:KV, Module.new).const_set(:Store, KvStore.new)
          scope.const_set(:WebFetch, Module.new).const_set(:Client, WebFetch.new)
          scope.module_eval(CODE_MODE_STEP)
        end
      end
    end
  end
end
