# frozen_string_literal: true

require_relative "registry"
require_relative "sections"
require_relative "body"
require_relative "table_view"
require_relative "environment"

module Kobako
  module Bench
    # The results page a session's result reads as, for kobako's
    # maintainers: every reading by the part of kobako it measures, with
    # its spread and, when a previous release ran, its value over that
    # release's. Its Release Changes section, between its markers, is
    # written by hand and kept as the page is generated again.
    module Ledger
      BEGIN_MARK = "<!-- whats-changed:begin -->"
      END_MARK = "<!-- whats-changed:end -->"
      PLACEHOLDER = "The maintainer writes this section after reading the results."
      INTRO = <<~MARKDOWN.chomp
        # kobako Benchmark Results

        This page gives all measurements of one session, to compare each release with the one before it.
        [README.md](README.md) describes the method and the workloads.
      MARKDOWN

      module_function

      # The page for +result+, keeping +whats_changed+, the hand-written
      # section's body, or a placeholder when there is none yet.
      def render(result, whats_changed = nil)
        rows = result["rows"].to_h { |row| [row["id"], row] }
        previous = !result["versions"]["previous"].nil?
        [INTRO, environment(result), reading(previous, result.fetch("method")), *readings(rows, previous),
         changes(whats_changed)].join("\n\n") << "\n"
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

      # A section per Group the result holds rows of, each table told by
      # its text, as the README's parts are.
      def readings(rows, previous)
        Sections::READINGS.filter_map do |group|
          Body.part(group.heading, group.text, group.tables, rows, previous: previous)
        end
      end

      # The test environment, with the previous release, the load at the
      # session's start and end, and whether the machine gives the counts
      # the regression gate judges by.
      def environment(result)
        previous = result["versions"]["previous"]
        start, finish = result["fingerprint"]["load"].map { |value| value&.round(2) }
        load = "#{start} at start, #{finish} at end"
        Environment.section(result, [["Previous release", previous ? Environment.build(previous) : "none"],
                                     ["Load average", "#{load}; #{result["gated"] ? "gate on" : "gate off"}"]])
      end

      TERMS = [
        ["Value", "Median of %<starts>d worker starts"],
        ["± n%", "Coefficient of variation (CV) of the %<starts>d results"],
        ["p50, p99", "Median and 99th percentile of the step times in one start"],
        ["(loaded)", "The load average stayed above 0.5 per core after 3 attempts, so the gate does not judge the row"],
        ["Gate on, gate off", "If the machine counts instructions, so the regression gate can run"]
      ].freeze
      PREVIOUS = ["vs. previous", "This release divided by the previous release; no value for a maximum"].freeze

      # What each column and term on the page means.
      def reading(previous, method)
        "## Value Definitions\n\nThe sentence before each table names its quantity. " \
          "The CV sets how many significant figures a value shows.\n\n" \
          "#{TableView.table(%w[Term Meaning], terms(method, previous))}"
      end

      def terms(method, previous)
        [*TERMS, (PREVIOUS if previous)].compact.map do |term, meaning|
          [term, format(meaning, starts: method["starts"])]
        end
      end

      def changes(whats_changed)
        "## Release Changes\n\n#{BEGIN_MARK}\n#{whats_changed || PLACEHOLDER}\n#{END_MARK}"
      end
    end
  end
end
