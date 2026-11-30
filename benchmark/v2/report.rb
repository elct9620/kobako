# frozen_string_literal: true

require_relative "registry"
require_relative "cells"

module Kobako
  module Bench
    module V2
      # The README a session's result reads as, for an agent framework's
      # author: the machine, each headline row's value against its
      # references and the previous release, and what each row measures.
      # Everything but the Release Changes section comes from the result and
      # the rows' registrations; that section, between its markers, is
      # written by hand and kept as the page is generated again.
      module Report
        BEGIN_MARK = "<!-- whats-changed:begin -->"
        END_MARK = "<!-- whats-changed:end -->"
        PLACEHOLDER = <<~MARKDOWN.chomp
          The maintainer writes this section after reading the results.

          | Change | Detail |
          |---|---|
          | Rows | none described yet |
        MARKDOWN

        # The headline scenarios in reading order: the id prefix of their
        # rows, the heading, and the question they answer.
        SCENARIOS = [
          ["headline/h1-", "Code Mode Step",
           "One step runs an agent's script on a reused Sandbox, calling its tools four times."],
          ["headline/h2-", "New Session",
           "A new session waits from building its Sandbox to its first step, by what is already cached."],
          ["headline/h3-", "Sessions Together",
           "Many sessions share one process, waiting on a model or running one per core at once."],
          ["headline/h4-", "Runaway Script",
           "A script that never ends is stopped, while a neighbour on another Thread keeps working."]
        ].freeze

        module_function

        # The page for +result+, keeping +whats_changed+, the hand-written
        # section's body, or a placeholder when there is none yet.
        def render(result, whats_changed = nil)
          rows = result["rows"]
          micro = micro(rows)
          [intro(micro), environment(result), reading, "## Headline",
           *SCENARIOS.filter_map { |prefix, heading, question| scenario(rows, prefix, heading, question) },
           micro, changes(whats_changed)].compact.join("\n\n") << "\n"
        end

        # Write the page for +result+ to +path+, keeping the Release Changes
        # section already there.
        def write(result, path)
          File.write(path, render(result, whats_changed(File.exist?(path) ? File.read(path) : "")))
        end

        # The hand-written section's body in +page+, or +nil+.
        def whats_changed(page)
          page[/#{Regexp.escape(BEGIN_MARK)}\n(.*?)\n#{Regexp.escape(END_MARK)}/m, 1]
        end

        # The page's opening, listing the Micro section when +micro+, its
        # text, is there.
        def intro(micro)
          sections = [["Environment", "Where the numbers come from"], ["Reading the Tables", "What each column means"],
                      ["Headline", "What a step, a session, and a runaway script cost"],
                      (["Micro", "What each part of a step costs against plain Ruby"] if micro),
                      ["Release Changes", "What moved since the previous release"]].compact
          <<~MARKDOWN.chomp
            # kobako Benchmark

            This page shows what kobako costs an agent framework choosing a sandbox, measured on one machine.
            `rake bench:v2` writes every number to `results.json`, and `rake bench:v2:readme` writes this page from it.

            #{table(%w[Section Answers], sections)}
          MARKDOWN
        end

        def environment(result)
          section("## Environment", "The numbers hold only for the machine and versions below.",
                  table(%w[Field Value], [*machine(result["fingerprint"]), *versions(result["versions"]),
                                          ["Gated", result["gated"] ? "yes" : "no"]]))
        end

        def machine(fingerprint)
          [["CPU", fingerprint["cpu"]], ["Cores", fingerprint["cores"]], ["OS", fingerprint["os"]],
           ["Ruby", fingerprint["ruby"]],
           ["Load average", fingerprint["load"].map { |load| load&.round(2) }.join(" → ")]]
        end

        def versions(versions)
          [["kobako", build(versions["current"])],
           ["Previous release", versions["previous"] ? build(versions["previous"]) : "none"],
           ["wasmtime", versions["current"]["wasmtime"]]]
        end

        def build(build) = "#{build["version"]} (`#{build["revision"][0, 9]}`)"

        def reading
          rows = [
            ["Value", "The median across worker starts"], ["Against", "How many times each reference the value is"],
            ["Previous", "The value over the previous release's"], ["new", "No previous release ran the row"],
            ["unstable", "Its counts spread too far to gate"], ["upper bound", "The largest value, never compared"]
          ]
          section("## Reading the Tables", "Each result table reads the same way.", table(%w[Term Means], rows))
        end

        def scenario(rows, prefix, heading, question)
          chosen = rows.select { |row| row["id"].start_with?(prefix) }
          return if chosen.empty?

          section("### #{heading}", question, results(chosen), definitions(chosen), references(chosen))
        end

        def micro(rows)
          chosen = rows.select { |row| row["id"].start_with?("micro/") }
          return if chosen.empty?

          section("## Micro", "Each micro row varies one part of a Code Mode step.",
                  results(chosen), definitions(chosen), references(chosen))
        end

        def changes(whats_changed)
          "## Release Changes\n\n#{BEGIN_MARK}\n#{whats_changed || PLACEHOLDER}\n#{END_MARK}"
        end

        def results(rows)
          table(%w[Row Value Against Previous], rows.map { |row| Cells.of(V2.fetch_row(row["id"]), row) })
        end

        def definitions(rows)
          table(%w[Row Measures], rows.map { |row| V2.fetch_row(row["id"]).then { |r| [r.title, r.unit] } })
        end

        def references(rows)
          named = rows.flat_map { |row| V2.fetch_row(row["id"]).references.map { |name, ref| [name, ref.title] } }
          table(%w[Reference Means], named.uniq) unless named.empty?
        end

        def section(heading, sentence, *visuals) = [heading, sentence, *visuals.compact].join("\n\n")

        def table(header, rows)
          lines = ["| #{header.join(" | ")} |", "|#{"---|" * header.size}"]
          lines.concat(rows.map { |cells| "| #{cells.join(" | ")} |" }).join("\n")
        end
      end
    end
  end
end
