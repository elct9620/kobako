# frozen_string_literal: true

require "test_helper"
require "tmpdir"

require_relative "../../benchmark/v2/report"
require_relative "../../benchmark/v2/rows/headline"
require_relative "../../benchmark/v2/rows/micro"

# The README a result reads as: each number from the result, set against
# its references and the previous release, and the hand-written section
# kept when the page is generated again.
class KobakoBenchV2ReportTest < Minitest::Test
  REPORT = Kobako::Bench::V2::Report

  def side(time) = { "time" => time, "instructions" => 1.0, "allocations" => 1.0, "spread" => 0.01 }

  FINGERPRINT = { "cpu" => "Test CPU", "cores" => 8, "os" => "TestOS 1", "ruby" => "ruby 3.4",
                  "load" => [1.0, 1.5] }.freeze
  CURRENT = { "version" => "0.33.0", "revision" => "0123456789abcdef", "wasmtime" => "50.0.3" }.freeze

  def result
    { "fingerprint" => FINGERPRINT, "versions" => { "previous" => nil, "current" => CURRENT }, "gated" => true,
      "rows" => [code_mode_step, runaway_loop, memory_bomb] }
  end

  def code_mode_step
    { "id" => "headline/h1-code-mode-step", "previous" => side(0.0005), "current" => side(0.0004),
      "references" => { "cruby" => 0.0001, "fork" => 0.0016 }, "gate" => "pass" }
  end

  def reported(name, value) = { "quantities" => { name => value }, "spread" => 0.1 }

  def runaway_loop
    { "id" => "headline/h4-runaway-loop", "previous" => reported("overshoot", 0.009),
      "current" => reported("overshoot", 0.011), "references" => { "kill" => { "overshoot" => 0.001 } },
      "gate" => "ungated" }
  end

  def memory_bomb
    { "id" => "headline/h4-memory-bomb", "previous" => nil, "current" => reported("stop", 0.0011),
      "references" => {}, "gate" => "new" }
  end

  def line(page, title) = page.lines.find { |line| line.start_with?("| #{title} |") }

  def test_a_timed_row_is_set_against_its_references_and_the_previous_release
    assert_equal "| One Code Mode step | 400 µs | 4.0× cruby, 0.25× fork | 0.80× |\n",
                 line(REPORT.render(result), "One Code Mode step"),
                 "a timed row must show its time, its ratio to each reference, and its ratio to the previous release"
  end

  def test_a_value_read_at_its_largest_is_never_compared_with_the_previous_release
    assert_equal "| A runaway loop past its timeout | 11.0 ms overshoot | 11× kill overshoot | upper bound |\n",
                 line(REPORT.render(result), "A runaway loop past its timeout"),
                 "an upper bound must be shown as one, never as a ratio to the previous release"
  end

  def test_a_row_the_previous_release_never_ran_is_new
    assert_match(/\| 1\.10 ms stop \| — \| new \|/, line(REPORT.render(result), "A memory bomb up to its cap"),
                 "a row without a previous value must be marked new, and one without references must say so")
  end

  def service_call
    { "id" => "micro/service-call-k20", "previous" => nil, "current" => side(0.00001),
      "references" => { "method" => 0.0000001 }, "gate" => "new" }
  end

  def test_a_micro_row_is_shown_in_a_micro_section_the_opening_lists
    page = REPORT.render(result.merge("rows" => [code_mode_step, service_call]))

    assert_match(/^\| Micro \| /, page, "a page with micro rows must list the Micro section in its opening")
    assert_equal "| A Service call | 10.0 µs | 100× method | new |\n", line(page, "A Service call"),
                 "a micro row must show what one call costs against its plain Ruby reference"
  end

  def test_a_page_without_micro_rows_lists_no_micro_section
    refute_match(/^\| Micro \| /, REPORT.render(result), "a page without micro rows must not list a Micro section")
  end

  def test_the_hand_written_section_is_kept_when_the_page_is_written_again
    Dir.mktmpdir do |dir|
      path = File.join(dir, "README.md")
      REPORT.write(result, path)
      File.write(path, File.read(path).sub(/(whats-changed:begin -->\n).*?(\n<!-- whats-changed:end)/m, "\\1Kept.\\2"))
      REPORT.write(result, path)

      assert_equal "Kept.", REPORT.whats_changed(File.read(path)),
                   "writing the page again must keep what the maintainer wrote in Release Changes"
    end
  end
end
