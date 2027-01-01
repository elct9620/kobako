# frozen_string_literal: true

require "test_helper"
require "tmpdir"

require_relative "../../benchmark/report"
require_relative "report_fixture"

# The README a result reads as, for an agent framework's author choosing a
# sandbox: a summary quoting the figures that decide it, the script every
# comparison runs, kobako set beside the other ways to isolate a step, where
# a step's time goes, how values grow beside the previous release, and the
# guest's VM beside CRuby, each table described before it and explained
# after it; a part none of whose rows ran left out.
class KobakoBenchReportTest < Minitest::Test
  include BenchReportFixture

  REPORT = Kobako::Bench::Report
  SECTIONS = Kobako::Bench::Sections

  def test_the_summary_sets_each_figure_beside_the_other_setups
    summary = part(REPORT.render(result([code_mode_step])), "Summary")

    assert_includes summary, "| Next script in a running sandbox | 400 µs | n/a | n/a |\n",
                    "a line must quote kobako's figure, and n/a where a setup has no such measure"
    refute_includes summary, "First script", "a line whose figures did not run must be left out"
  end

  def test_the_summary_notes_what_its_table_leaves_out
    summary = part(REPORT.render(result([code_mode_step])), "Summary")

    assert_includes summary, "|\n\n99% of next scripts take at most 900 µs.",
                    "a note must follow the table and quote the step's 99th percentile"
    refute_includes summary, "first sandbox", "a note whose figures did not run must be left out"
  end

  def test_the_step_every_comparison_runs_is_shown_as_its_script
    assert_includes part(REPORT.render(result([code_mode_step])), "Code Mode Step"),
                    "```ruby\n#{Kobako::Bench::Workloads::CODE_MODE_STEP}```",
                    "the page must show the script that every comparison runs"
  end

  def test_a_table_is_described_before_it_and_explained_after_it
    page = REPORT.render(result([code_mode_step]))
    latency = SECTIONS::ISOLATION.first
    table = page.index("| Setup | Cold start |")

    assert_operator page.index(latency.text), :<, table, "what runs must be described before the table"
    assert_operator page.index(latency.notes.join(" ")), :>, table, "how to read it must follow the table"
  end

  def test_each_way_to_isolate_a_step_is_a_row_with_a_cell_per_workload
    page = REPORT.render(result([code_mode_step]))

    assert_includes page, "| Setup | Cold start | Warm start | Stop time, max |\n",
                    "the approaches must share one column per workload"
    assert_equal "| Forked child | 1.60 ms | n/a | — |\n", line(page, "Isolation", "Forked child"),
                 "a workload an approach has no unit for must read n/a, and one not measured a dash"
    assert_equal "| kobako | — | 400 µs | — |\n", line(page, "Isolation", "kobako"),
                 "kobako's row must take kobako's own value of each workload"
  end

  def test_memory_and_cpu_are_never_in_one_table
    isolation = part(REPORT.render(result([waiting_sessions])), "Isolation")

    assert_equal ["Memory of Waiting Sessions", "CPU of Waiting Sessions"],
                 isolation.scan(/^### (.*Waiting.*)$/).flatten,
                 "each quantity of waiting sessions must have a table of its own, its heading naming the quantity"
    assert_equal 2, isolation.scan("| Sessions waiting | kobako | Forked child | kobako ÷ Forked child |\n").size,
                 "each table must run its rows along the number of sessions and set kobako beside a forked child"
  end

  def test_no_isolation_is_compared_only_in_the_vm
    page = REPORT.render(result([code_mode_step, vm_loop]))

    refute_includes part(page, "Isolation"), "CRuby", "a run with no isolation must not be a setup to isolate with"
    assert_equal "| Loop script | 4.00 ms | 1.00 ms | 4.0× |\n", line(page, "mruby VM", "Loop script"),
                 "a script must show kobako, CRuby, and kobako over CRuby"
  end

  def test_a_value_shows_no_more_figures_than_its_spread_allows
    loop = spread_over(vm_loop.merge("current" => side(0.00412)), [0.00412, 0.002, 0.006])

    assert_equal "| Loop script | 4 ms ± 50% | 1.00 ms | 4.1× |\n",
                 line(REPORT.render(result([loop])), "mruby VM", "Loop script"),
                 "a value spreading by half must show one significant figure and its spread in its cell, " \
                 "its reference three figures"
  end

  def test_a_step_is_split_into_its_segments_and_its_percentiles
    page = REPORT.render(result([code_mode_step]))

    assert_equal "| Code Mode step | 400 µs | 30.0 µs | 350 µs | 60.0 µs | 10.0 µs |\n",
                 line(page, "Cost Breakdown", "Code Mode step"),
                 "a step must show its time beside the setup, guest, service, and wait of its recorded runs"
    assert_includes part(page, "Cost Breakdown"), "| Code Mode step | 400 µs | 390 µs | 900 µs |\n",
                    "a step must show its mean beside the p50 and p99 of its step times"
  end

  def test_a_value_with_no_counterpart_is_set_beside_the_previous_release
    page = REPORT.render(result([argument(0.00004)], previous: BUILD))

    assert_includes part(page, "Scaling"), "| String size | Argument | vs. previous | Result | vs. previous |\n",
                    "each way a String crosses must be a column, each followed by its ratio to the previous release"
    assert_equal "| 64 B | 20.0 µs | 0.50× | — | — |\n", line(page, "Scaling", "64 B"),
                 "a payload size must show kobako's value and its ratio to the previous release in each way's columns"
  end

  def test_a_part_holding_none_of_the_rows_is_left_out
    page = REPORT.render(result([code_mode_step]))

    assert_includes page, "## Cost Breakdown", "a part with a row that ran must appear"
    refute_includes page, "## Scaling", "a part none of whose rows ran must not appear"
  end

  def test_a_row_no_reading_shows_is_refused
    error = assert_raises(ArgumentError) do
      REPORT.render(result([code_mode_step.merge("id" => "headline/h9-unplaced")]))
    end

    assert_match(%r{headline/h9-unplaced}, error.message, "a row with no place in the pages must be named")
  end

  def test_every_registered_row_has_a_reading
    missing_ids = Kobako::Bench.rows.map(&:id).grep(%r{\A(headline|features|micro)/}) - SECTIONS.row_ids

    assert_empty missing_ids, "every headline, feature, and micro row must be read in benchmark/sections/readings.rb"
  end

  def test_the_project_readme_quotes_the_summary_between_its_marks
    Dir.mktmpdir do |dir|
      path = File.join(dir, "README.md")
      File.write(path, "Before\n\n#{REPORT::SUMMARY_MARKS.join("\nstale\n")}\n\nAfter\n")
      REPORT.quote(result([code_mode_step]), path)
      page = File.read(path)

      assert_includes page, "| 400 µs |", "the summary must be quoted between the marks"
      refute_includes page, "stale", "what the marks held before must be replaced"
      assert_match(/\ABefore\n.*After\n\z/m, page, "what lies outside the marks must be kept")
    end
  end
end
