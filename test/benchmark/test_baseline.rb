# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/baseline"

# A session on the current version alone, judged against the result the
# previous release committed, only when both ran on one machine.
class KobakoBenchBaselineTest < Minitest::Test
  BASELINE = Kobako::Bench::Baseline
  MACHINE = { "cpu" => "Test CPU", "cores" => 8, "os" => "TestOS 1", "ruby" => "ruby 3.4" }.freeze

  def side(instructions) = { "time" => 0.001, "instructions" => instructions, "allocations" => 10.0, "spread" => 0.0 }

  def result(version, rows, fingerprint: MACHINE)
    { "fingerprint" => fingerprint, "versions" => { "current" => { "version" => version } }, "gated" => true,
      "rows" => rows.map { |id, instructions| { "id" => id, "previous" => nil, "current" => side(instructions) } } }
  end

  def test_each_row_is_judged_against_the_stored_release
    stored = result("0.33.0", [["a", 100.0], ["b", 100.0]])
    judged = BASELINE.attach(result("0.34.0", [["a", 100.0], ["b", 150.0], ["c", 100.0]]), stored)

    assert_equal({ "a" => "pass", "b" => "regression", "c" => "new" }, judged["rows"].to_h { [_1["id"], _1["gate"]] },
                 "a row must be judged by its counts against the stored release's, and a row it lacks must be new")
    assert_equal "0.33.0", judged["versions"]["previous"]["version"],
                 "the stored release must be named as the previous version"
  end

  def test_a_stored_result_from_another_machine_is_refused
    error = assert_raises(RuntimeError) do
      BASELINE.attach(result("0.34.0", []), result("0.33.0", [], fingerprint: MACHINE.merge("ruby" => "ruby 3.5")))
    end

    assert_match(/another ruby; rake bench:ab/, error.message,
                 "a stored result from another machine must be refused and the side-by-side run named")
  end

  # Git's empty tree, which every repository holds, even a shallow clone
  # with no tag: a ref with no file at all, so with no committed result.
  EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"

  def test_a_ref_with_no_committed_result_has_no_baseline
    assert_nil BASELINE.stored(EMPTY_TREE), "a release that committed no result must give no previous side"
  end
end
