# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/driver"

# A session runs each row in real worker processes on a built kobako and
# merges what they report. What one sample holds is Measure's, and how
# builds are compared is Result's; here, only the workers. Both sides are
# the working tree, which is already built, so no build runs.
class KobakoBenchDriverTest < Minitest::Test
  include GuestGuard

  ROOT = File.expand_path("../..", __dir__)
  SMOKE = File.expand_path("smoke_rows.rb", __dir__)
  BUSY = File.expand_path("busy_machine.rb", __dir__)
  # Samples as short as their iterations, and no wait for the load, so a
  # session takes seconds on any machine and takes each sample once.
  PACE = { run_duration: 0, wait: 0, attempts: 1 }.freeze
  # Seconds a worker running rows may be silent before the hung-row test
  # takes it as hung: past any smoke row but the hung one, which never
  # ends. A priming worker is held only to the driver's own bound.
  STALL = 5

  def setup
    require_guest_binary(File.join(ROOT, "data", "kobako.wasm"), build: "rake wasm:build")
  end

  # One session of a single start over +rows+, its progress kept off the
  # test's output.
  def call(rows, pace: PACE)
    result = nil
    capture_io do
      result = Kobako::Bench::Driver.new(roots: { "current" => ROOT }, starts: 1, requires: [SMOKE], rows:,
                                         pace:).call
    end
    result
  end

  def test_each_row_is_measured_in_a_worker_of_its_kind
    rows = call(%w[smoke/eval smoke/first-sandbox])["rows"].to_h { |row| [row["id"], row["current"]] }

    assert_operator rows["smoke/eval"]["time"], :>, 0, "a shared row must come back timed from the shared worker"
    assert_operator rows["smoke/first-sandbox"]["time"], :>, 0,
                    "a row alone must come back timed from a worker of its own"
  end

  def test_a_session_with_no_row_still_names_its_build
    result = call([])

    assert_empty result["rows"], "a session given no row must measure none"
    assert_equal [Kobako::VERSION, IO.popen(["git", "-C", ROOT, "rev-parse", "HEAD"], &:read).strip],
                 result["versions"]["current"].values_at("version", "revision"),
                 "a session given no row must still record the version and revision its priming worker loaded"
  end

  def test_a_row_no_one_registered_is_refused_before_any_worker_starts
    error = assert_raises(ArgumentError) do
      Kobako::Bench::Driver.new(roots: { "current" => ROOT }, requires: [SMOKE], rows: ["smoke/missing"])
    end

    assert_match(%r{no row named smoke/missing}, error.message, "an unknown row id must be named in the refusal")
  end

  def test_a_hung_row_stops_the_session_and_is_named_instead_of_holding_it
    error = nil
    _, progress = capture_io { error = assert_raises(RuntimeError) { hung_session } }

    assert_match(%r{silent for #{STALL}s in smoke/hung}, error.message,
                 "a hung row must be named when the session stops")
    assert_match(%r{current shared smoke/eval\n.*current shared smoke/hung}m, progress,
                 "each row must be reported as its worker starts it")
  end

  # Two takes, each after a wait longer than the seconds a row may take.
  def test_a_row_waiting_for_a_busy_machine_is_not_taken_as_hung
    result = nil
    capture_io do
      result = Kobako::Bench::Driver.new(roots: { "current" => ROOT }, starts: 1, requires: [SMOKE, BUSY],
                                         rows: ["smoke/eval"],
                                         pace: { run_duration: 0, wait: 5, attempts: 2, stall: 4 }).call
    end

    assert result["rows"].first["current"]["loaded"],
           "a row whose machine stays busy must be measured and marked as loaded, not stopped as hung while it waits"
  end

  def hung_session
    Kobako::Bench::Driver.new(roots: { "current" => ROOT }, starts: 1, requires: [SMOKE],
                              rows: %w[smoke/eval smoke/hung], pace: { **PACE, stall: STALL }).call
  end
end
