# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/baseline"

# A session on the current version alone, judged against the newest result
# committed, the previous release's, only when both ran on one machine.
class KobakoBenchBaselineTest < Minitest::Test
  BASELINE = Kobako::Bench::Baseline
  MACHINE = { "cpu" => "Test CPU", "cores" => 8, "os" => "TestOS 1", "ruby" => "ruby 3.4" }.freeze

  def side(instructions) = { "time" => 0.001, "instructions" => instructions, "allocations" => 10.0, "spread" => 0.0 }

  def result(version, rows, fingerprint: MACHINE)
    { "fingerprint" => fingerprint, "versions" => { "current" => { "version" => version } }, "gated" => true,
      "rows" => rows.map { |id, instructions| { "id" => id, "previous" => nil, "current" => side(instructions) } } }
  end

  def test_each_row_is_judged_against_the_stored_release
    baseline = result("0.33.0", [["a", 100.0], ["b", 100.0]])
    session = BASELINE.attach(result("0.34.0", [["a", 100.0], ["b", 150.0], ["c", 100.0]]), baseline)

    assert_equal({ "a" => "pass", "b" => "regression", "c" => "new" }, session["rows"].to_h { [_1["id"], _1["gate"]] },
                 "a row must be judged by its counts against the stored release's, and a row it lacks must be new")
    assert_equal "0.33.0", session["versions"]["previous"]["version"],
                 "the stored release must be named as the previous version"
  end

  def test_a_stored_result_from_another_machine_is_refused
    error = assert_raises(RuntimeError) { BASELINE.refuse(MACHINE, MACHINE.merge("ruby" => "ruby 3.5")) }

    assert_match(/another ruby; rake bench:ab/, error.message,
                 "a stored result from another machine must be refused and the side-by-side run named")
  end

  # A row the driver refuses at once, so a session that reaches the driver
  # raises ArgumentError instead of measuring.
  MISSING_ROWS = ["smoke/missing"].freeze

  def test_a_session_on_another_machine_is_refused_before_the_driver_starts
    error = with_machine(MACHINE.merge("os" => "OtherOS 2"), baseline: result("0.33.0", [])) do
      assert_raises(RuntimeError) { BASELINE.session(rows: MISSING_ROWS) }
    end

    assert_match(/another os; rake bench:ab/, error.message,
                 "Baseline.session on a machine the stored result did not run on must refuse before measuring")
  end

  def test_a_session_is_judged_against_the_result_committed_by_now
    refs = []
    with_machine(MACHINE.merge("os" => "OtherOS 2"), baseline: result("0.33.0", []), refs:) do
      assert_raises(RuntimeError) { BASELINE.session(rows: MISSING_ROWS) }
    end

    assert_equal [Kobako::Bench::Build.git("rev-parse", "HEAD")], refs,
                 "Baseline.session given no ref must read the result at HEAD, by its commit so that a rerun " \
                 "after the new result is committed is judged against the same one"
  end

  # Run the block with this machine read as +fingerprint+ and every ref
  # holding +baseline+, each ref read added to +refs+.
  def with_machine(fingerprint, baseline:, refs: [])
    collect_method = Kobako::Bench::Fingerprint.method(:collect)
    baseline_method = BASELINE.method(:baseline)
    Kobako::Bench::Fingerprint.define_singleton_method(:collect) { fingerprint }
    BASELINE.define_singleton_method(:baseline) { |ref| baseline.tap { refs << ref } }
    yield
  ensure
    Kobako::Bench::Fingerprint.define_singleton_method(:collect, collect_method)
    BASELINE.define_singleton_method(:baseline, baseline_method)
  end

  # Git's empty tree, which every repository holds, even a shallow clone
  # with no tag: a ref with no file at all, so with no committed result.
  EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"

  def test_a_ref_with_no_committed_result_has_no_baseline
    assert_nil BASELINE.baseline(EMPTY_TREE), "a commit holding no result must give no previous side"
  end
end
