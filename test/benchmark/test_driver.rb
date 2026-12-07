# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/driver"
require_relative "../../benchmark/measure"

# A session runs each row in real worker processes on a built kobako and
# merges what they measured. Both sides here are the working tree, which
# is already built, so no build runs.
class KobakoBenchDriverTest < Minitest::Test
  include GuestGuard

  ROOT = File.expand_path("../..", __dir__)
  SMOKE = File.expand_path("smoke_rows.rb", __dir__)
  # Samples as short as their iterations, and no wait for the load, so a
  # session takes seconds on any machine and takes each sample once.
  PACE = { run_duration: 0, wait: 0, attempts: 1 }.freeze
  # Seconds a worker may be silent before the hung-row test takes it as hung.
  STALL = 15

  def setup
    require_guest_binary(File.join(ROOT, "data", "kobako.wasm"), build: "rake wasm:build")
  end

  def session(roots)
    call(roots: roots, rows: %w[smoke/eval smoke/first-sandbox smoke/timed-only smoke/reported])
  end

  # One session of a single start over the smoke rows, its progress kept
  # off the test's output.
  def call(**fields)
    result = nil
    capture_io { result = Kobako::Bench::Driver.new(starts: 1, requires: [SMOKE], pace: PACE, **fields).call }
    result
  end

  def row(result, id) = result["rows"].find { |row| row["id"] == id }

  def test_a_row_registered_without_counts_is_timed_only
    timed = row(session({ "current" => ROOT }), "smoke/timed-only")["current"]

    assert_nil timed["instructions"], "a row registered with instructions: false must carry no count to gate on"
    assert_operator timed["time"], :>, 0, "a row registered with instructions: false must still be timed"
  end

  def test_a_session_measures_each_row_in_its_worker
    result = session({ "current" => ROOT })
    eval_row = row(result, "smoke/eval")

    assert_operator eval_row["current"]["time"], :>, 0, "a shared row must be timed in its worker"
    assert_operator eval_row["current"]["segments"]["guest"], :>, 0, "a shared row must record its guest segment"
    assert_operator eval_row["references"]["CRuby"], :>, 0, "a shared row must time its references"
    assert_operator row(result, "smoke/first-sandbox")["current"]["time"], :>, 0,
                    "a row alone must be timed in a worker of its own"
  end

  def test_a_row_reporting_quantities_keeps_what_its_step_answered
    reported = row(session({ "current" => ROOT }), "smoke/reported")
    steps = Kobako::Bench::Measure::WARMUP + Kobako::Bench.fetch_row("smoke/reported").iterations

    assert_equal({ "count" => steps, "size" => 1024 }, reported["current"]["quantities"],
                 "a reported quantity must be read as the row declares: its largest value, or its median")
    assert_nil reported["current"]["time"], "a row reporting its own quantities must not be timed"
    assert_equal({ "count" => 1, "size" => 2048 }, reported["references"]["plain"],
                 "a reference of a reporting row must keep the quantities its work answered")
  end

  def test_a_row_with_a_minus_step_reads_what_its_step_adds_per_repeat
    result = call(roots: { "current" => ROOT }, rows: %w[smoke/paired])
    current = row(result, "smoke/paired")["current"]
    paired = current["samples"].first["paired"]

    %w[time allocations].each do |key|
      assert_in_delta (paired["step"][key] - paired["minus"][key]) / 4, current[key], 1e-12,
                      "a row's #{key} must be what its step adds to its minus step, over the repeats it names"
    end
  end

  def test_a_session_without_a_previous_version_marks_every_row_new
    assert_equal %w[new new new new], session({ "current" => ROOT })["rows"].map { |row| row["gate"] },
                 "a session without a previous version must mark every row new"
  end

  def test_a_session_records_which_build_each_version_loaded
    build = session({ "current" => ROOT })["versions"]["current"]

    assert_equal IO.popen(["git", "-C", ROOT, "rev-parse", "HEAD"], &:read).strip, build["revision"],
                 "the result must name the revision the current version was built from"
    refute build.key?("bundle"), "the result must keep no path from the machine it ran on"
  end

  def test_a_session_with_no_row_still_names_its_build
    result = call(roots: { "current" => ROOT }, rows: [])

    assert_empty result["rows"], "a session given no row must measure none"
    assert_equal Kobako::VERSION, result["versions"]["current"]["version"],
                 "a session given no row must still record the build it loaded"
  end

  def test_a_row_no_one_registered_is_refused_before_any_worker_starts
    error = assert_raises(ArgumentError) do
      Kobako::Bench::Driver.new(roots: { "current" => ROOT }, requires: [SMOKE], rows: ["smoke/missing"])
    end

    assert_match(%r{no row named smoke/missing}, error.message, "an unknown row id must be named in the refusal")
  end

  # The stall outlasts the priming worker, which compiles the Guest Binary
  # into an empty cache and stays silent while it does, seconds longer on
  # a loaded machine; only the hung row is quiet for that long.
  def test_a_hung_row_stops_the_session_and_is_named_instead_of_holding_it
    error = nil
    _, progress = capture_io { error = assert_raises(RuntimeError) { hung_session } }

    assert_match(%r{silent for #{STALL}s in smoke/hung}, error.message,
                 "a hung row must be named when the session stops")
    assert_match(%r{current shared smoke/eval\n.*current shared smoke/hung}m, progress,
                 "each row must be reported as its worker starts it")
  end

  def hung_session
    Kobako::Bench::Driver.new(roots: { "current" => ROOT }, starts: 1, requires: [SMOKE],
                              rows: %w[smoke/eval smoke/hung], pace: { **PACE, stall: STALL }).call
  end

  def test_two_versions_on_one_build_refuse_to_compare
    error = assert_raises(RuntimeError) { session({ "previous" => ROOT, "current" => ROOT }) }

    assert_match(/both versions loaded/, error.message,
                 "two versions loading one native extension must stop the session instead of passing every row")
  end
end
