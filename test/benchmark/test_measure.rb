# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/measure"
require_relative "smoke_rows"

# What one sample of a row holds, as a worker measures it: its time, its
# counts, its segments, its references', or the values its step reports.
class KobakoBenchMeasureTest < Minitest::Test
  include GuestGuard

  MEASURE = Kobako::Bench::Measure
  ROOT = File.expand_path("../..", __dir__)

  # Samples as short as their iterations, so each row takes milliseconds.
  def setup
    require_guest_binary(File.join(ROOT, "data", "kobako.wasm"), build: "rake wasm:build")
    @duration = Kobako::Bench::Timing.run_duration
    Kobako::Bench::Timing.run_duration = 0
  end

  def teardown
    Kobako::Bench::Timing.run_duration = @duration
  end

  def row(id) = Kobako::Bench.fetch_row(id)

  def test_a_row_registered_without_counts_is_timed_only
    timed = MEASURE.shared(row("smoke/timed-only"))

    assert_nil timed["instructions"], "a row registered with instructions: false must carry no count to gate on"
    assert_operator timed["time"], :>, 0, "a row registered with instructions: false must still be timed"
  end

  def test_a_shared_row_is_timed_with_its_segments_and_references
    sample = MEASURE.shared(row("smoke/eval"))

    assert_operator sample["time"], :>, 0, "a shared row must be timed"
    assert_operator sample["segments"]["guest"], :>, 0, "a shared row must record its guest segment"
    assert_operator sample["references"]["CRuby"], :>, 0, "a shared row must time its references"
  end

  def test_a_row_alone_is_timed_from_its_first_step
    assert_operator MEASURE.alone(row("smoke/first-sandbox"))["time"], :>, 0,
                    "a row alone must be timed over its one cold step"
  end

  def test_a_row_reporting_quantities_keeps_what_its_step_answered
    reported = MEASURE.shared(row("smoke/reported"))
    steps = MEASURE::WARMUP + row("smoke/reported").iterations

    assert_equal({ "count" => steps, "size" => 1024 }, reported["quantities"],
                 "a reported quantity must be read as the row declares: its largest value, or its median")
    assert_nil reported["time"], "a row reporting its own quantities must not be timed"
    assert_equal({ "count" => 1, "size" => 2048 }, reported["references"]["plain"],
                 "a reference of a reporting row must keep the quantities its work answered")
  end

  def test_a_row_with_a_minus_step_reads_what_its_step_adds_per_repeat
    sample = MEASURE.shared(row("smoke/paired"))
    paired = sample["paired"]

    %w[time allocations].each do |key|
      assert_in_delta (paired["step"][key] - paired["minus"][key]) / 4, sample[key], 1e-12,
                      "a row's #{key} must be what its step adds to its minus step, over the repeats it names"
    end
  end
end
