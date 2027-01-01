# frozen_string_literal: true

require "test_helper"
require "tmpdir"

require_relative "../../benchmark/ledger"
require_relative "report_fixture"

# The results page a result reads as, for kobako's maintainers: every
# reading with its spread in its cell and, when a previous release ran, its value over
# that release's; a group none of whose rows ran left out, and the
# hand-written section kept when the page is generated again.
class KobakoBenchLedgerTest < Minitest::Test
  include BenchReportFixture

  LEDGER = Kobako::Bench::Ledger
  def test_a_reading_shows_its_spread_in_its_own_cell
    step = spread_over(code_mode_step, [0.0004, 0.00044, 0.00036])

    assert_equal "| #{STEP} | 400 µs ± 10% |\n", line(LEDGER.render(result([step])), "Invocation", STEP),
                 "a reading must show the coefficient of variation across worker starts beside its value, " \
                 "in one cell, as benchstat does"
  end

  def test_a_loaded_reading_is_marked_beside_its_value
    loaded_step = code_mode_step.merge("current" => code_mode_step["current"].merge("loaded" => true))

    assert_equal "| #{STEP} | 400 µs (loaded) |\n", line(LEDGER.render(result([loaded_step])), "Invocation", STEP),
                 "a reading measured on a busy machine must be marked loaded"
  end

  def test_a_table_names_its_rows_dimension_and_its_quantity
    page = LEDGER.render(result([code_mode_step]))

    assert_includes page, "| Step | Time per step |\n",
                    "a table's header must name what its rows vary in and the quantity its column holds"
  end

  def test_a_reading_is_set_against_the_previous_release_only_when_one_ran
    first = LEDGER.render(result([code_mode_step]))
    later = LEDGER.render(result([code_mode_step(previous: side(0.0005))], previous: BUILD))

    refute_includes first, "vs. previous", "a first release must have no comparison column"
    assert_equal "| #{STEP} | 400 µs | 0.80× |\n", line(later, "Invocation", STEP),
                 "a reading must show its value over the previous release's when a previous release ran"
  end

  def test_a_value_read_at_its_largest_is_never_compared
    label = "Infinite loop, time past its 50 ms timeout, max"

    assert_equal "| #{label} | 11.0 ms | — |\n",
                 line(LEDGER.render(result([runaway_loop], previous: BUILD)), "Limits", label),
                 "a value read at its largest must never be compared with the previous release"
  end

  def test_a_group_holding_none_of_the_rows_is_left_out
    refute_includes LEDGER.render(result([code_mode_step])), "## Boundary",
                    "a group of readings none of whose rows ran must not appear"
  end

  def test_the_hand_written_section_is_kept_when_the_page_is_written_again
    Dir.mktmpdir do |dir|
      path = File.join(dir, "RESULTS.md")
      LEDGER.write(result([code_mode_step]), path)
      File.write(path, File.read(path).sub(/(whats-changed:begin -->\n).*?(\n<!-- whats-changed:end)/m, "\\1Kept.\\2"))
      LEDGER.write(result([code_mode_step]), path)

      assert_equal "Kept.", LEDGER.whats_changed(File.read(path)),
                   "writing the page again must keep what the maintainer wrote in Release Changes"
    end
  end
end
