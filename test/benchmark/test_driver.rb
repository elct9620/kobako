# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/v2/driver"

# A session runs each row in real worker processes on a built kobako and
# merges what they measured. Both sides here are the working tree, which
# is already built, so no build runs.
class KobakoBenchV2DriverTest < Minitest::Test
  include GuestGuard

  ROOT = File.expand_path("../..", __dir__)
  SMOKE = File.expand_path("smoke_rows.rb", __dir__)

  def setup
    require_guest_binary(File.join(ROOT, "data", "kobako.wasm"), build: "rake wasm:build")
  end

  def session(roots)
    Kobako::Bench::V2::Driver.new(roots: roots, starts: 1, requires: [SMOKE],
                                  rows: %w[smoke/eval smoke/first-sandbox]).call
  end

  def test_a_session_measures_each_row_in_its_worker
    result = session({ "current" => ROOT })
    eval_row, first_row = result["rows"].map { |row| row["current"] }

    assert_operator eval_row["time"], :>, 0, "a shared row must be timed in its worker"
    assert_operator eval_row["segments"]["guest"], :>, 0, "a shared row must record its guest segment"
    assert_operator first_row["time"], :>, 0, "a row alone must be timed in a worker of its own"
    assert_operator result["rows"].first["references"]["cruby"], :>, 0, "a shared row must time its references"
  end

  def test_a_session_without_a_previous_version_marks_every_row_new
    assert_equal %w[new new], session({ "current" => ROOT })["rows"].map { |row| row["gate"] },
                 "a session without a previous version must mark every row new"
  end

  def test_a_session_records_which_build_each_version_loaded
    build = session({ "current" => ROOT })["versions"]["current"]

    assert_equal File.realpath(Dir[File.join(ROOT, "lib", "kobako", "kobako.{bundle,so}")].first), build["bundle"],
                 "the result must name the native extension the current version loaded"
  end

  def test_two_versions_on_one_build_refuse_to_compare
    error = assert_raises(RuntimeError) { session({ "previous" => ROOT, "current" => ROOT }) }

    assert_match(/both versions loaded/, error.message,
                 "two versions loading one native extension must stop the session instead of passing every row")
  end
end
