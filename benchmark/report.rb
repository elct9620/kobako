# frozen_string_literal: true

require_relative "registry"
require_relative "sections"
require_relative "body"
require_relative "environment"
require_relative "workloads"

module Kobako
  module Bench
    # The README a session's result reads as, for an agent framework's
    # author choosing a sandbox: the figures that decide it, the machine and
    # the method, the step every comparison runs, then kobako beside process
    # isolation, where a step's time goes, how values grow, and the guest's
    # VM beside CRuby. Every reading, release to release, is on the results
    # page.
    module Report
      INTRO = <<~MARKDOWN.chomp
        # kobako Benchmark

        This page shows the cost of kobako for an agent framework that chooses a sandbox.
        [RESULTS.md](RESULTS.md) gives all measurements.
      MARKDOWN
      SUMMARY_MARKS = ["<!-- benchmark-summary:begin -->", "<!-- benchmark-summary:end -->"].freeze

      module_function

      # The page for +result+. Every row in +result+ must have a place in
      # Sections.
      def render(result)
        ensure_placed(result["rows"])
        rows = rows(result)
        lead = ("## Summary\n\n#{summary(rows)}" if summary(rows))
        [INTRO, *lead, Environment.section(result), format(METHOD, **sampling(result)), STEP,
         *Body.parts(rows, !result["versions"]["previous"].nil?)]
          .join("\n\n") << "\n"
      end

      def write(result, path) = File.write(path, render(result))

      # Replace the summary between SUMMARY_MARKS in the page at +path+,
      # as the project's README quotes it.
      def quote(result, path)
        begins, ends = SUMMARY_MARKS
        text = [begins, summary(rows(result)), "", conditions(result), ends].join("\n")
        File.write(path, File.read(path).sub(/#{Regexp.escape(begins)}.*?#{Regexp.escape(ends)}/m) { text })
      end

      def rows(result) = result["rows"].to_h { |row| [row["id"], row] }

      # How the session sampled: its starts and the seconds a sample ran at
      # least.
      def sampling(result) = result.fetch("method").to_h { |key, value| [key.to_sym, value] }

      def summary(rows) = TableView.summary(Sections::SUMMARY, rows)

      def ensure_placed(rows)
        unplaced_ids = rows.map { |row| row["id"] } - Sections.row_ids
        return if unplaced_ids.empty?

        raise ArgumentError, "no reading in benchmark/sections/ shows #{unplaced_ids.join(", ")}"
      end

      # Where the figures hold, in one sentence.
      def conditions(result)
        fingerprint = result["fingerprint"]
        "These values are from #{fingerprint["cpu"]} with #{fingerprint["ruby"][/\Aruby \S+/]} and kobako " \
          "#{result["versions"]["current"]["version"]}."
      end

      METHOD = <<~MARKDOWN.chomp
        ## Method

        The benchmark repeats one measurement cycle %<starts>d times:

        1. Start a worker process for this release.
        2. Run 3 warm-up steps for each measurement. The first cold start in a process has no warm-up.
        3. Before each measurement, wait until the load average is at most 0.5 per core.
        4. Run each measurement for at least %<run_duration>g s and at least its set number of steps. Record the time of each step.
        5. If the load average was above 0.5 per core at the start or the end, do the measurement again, up to 3 times.

        The values of the previous release come from its committed result, on the same machine.
        If the machine or Ruby changes, `rake bench:ab` runs the two releases in one session, in alternate order.

        Each value is the median of the %<starts>d results, as `benchmark_driver --repeat-result median` gives it.
        p50 and p99 are the median and the 99th percentile of the step times in one result.
        The value after ± is the coefficient of variation (CV) of the %<starts>d kobako results.
        The CV sets how many significant figures a kobako value shows.
        The values of the other setups have 3 significant figures.
        A ratio below 1× shows that kobako uses less than the other setup.

        `rake bench` writes all values to `results.json`. `rake bench:readme` writes this page from that file.
      MARKDOWN

      STEP = <<~MARKDOWN.chomp
        ## Code Mode Step

        An agent in Code Mode writes one script for each step, and the script calls tools.
        All comparisons on this page run this script, unless a section gives a different one.
        The tools are Services that give fixed data from memory, so no step uses the network.

        ```ruby
        #{Workloads::CODE_MODE_STEP.chomp}
        ```
      MARKDOWN
    end
  end
end
