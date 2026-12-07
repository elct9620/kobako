# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/merge"

# Rows measured again replace their own in the result, only when both
# come from one machine and the same builds.
class KobakoBenchMergeTest < Minitest::Test
  MERGE = Kobako::Bench::Merge
  MACHINE = { "cpu" => "Test CPU", "cores" => 8, "os" => "TestOS 1", "ruby" => "ruby 3.4" }.freeze
  BUILD = { "version" => "0.34.0", "wasmtime" => "51.0.0", "source" => "abc", "revision" => "1" }.freeze

  def result(rows, fingerprint: MACHINE, build: BUILD, gated: true)
    { "fingerprint" => fingerprint, "versions" => { "current" => build }, "gated" => gated,
      "rows" => rows.map { |id, time| { "id" => id, "current" => { "time" => time } } } }
  end

  def test_a_rerun_row_replaces_its_own_and_a_new_one_is_added
    merged = MERGE.into(result([["a", 1], ["b", 2]]), result([["b", 3], ["c", 4]], gated: false))

    assert_equal [["a", 1], ["b", 3], ["c", 4]], merged["rows"].map { |row| [row["id"], row["current"]["time"]] },
                 "a rerun row must take its row's place and a new row must follow the others"
    refute merged["gated"], "a merge must be gated only when both results were"
  end

  def test_a_rerun_of_another_build_or_machine_is_refused
    assert_raises(RuntimeError, "a rerun of another source must be refused") do
      MERGE.into(result([]), result([], build: BUILD.merge("source" => "def")))
    end
    error = assert_raises(RuntimeError) { MERGE.into(result([]), result([], fingerprint: MACHINE.merge("cores" => 4))) }

    assert_match(/cores/, error.message, "a refusal must name what differs on the machine")
  end

  def test_a_rerun_from_another_commit_of_the_same_source_is_merged
    merged = MERGE.into(result([]), result([["a", 1]], build: BUILD.merge("revision" => "2")))

    assert_equal ["a"], merged["rows"].map { |row| row["id"] }, "a commit that changes no source must not refuse"
  end
end
