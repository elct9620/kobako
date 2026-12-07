# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/result"

# Whether a session gates at all: only the platform's counter decides, as
# each row carries the load it was measured under and is judged by that.
class KobakoBenchResultTest < Minitest::Test
  RESULT = Kobako::Bench::Result

  def test_a_session_gates_exactly_where_instructions_are_counted
    assert_equal !Kobako::Bench::Counter.instructions.nil?, RESULT.gated?,
                 "a session must gate exactly when the platform counts instructions, whatever its load"
  end

  def build(bundle) = { "version" => "0.33.0", "revision" => "abc", "bundle" => bundle }

  def collected(*builds) = builds.to_h { |label, bundle| [label, Collected.new(builds: [build(bundle)])] }

  # What one version's workers reported: only the build matters here.
  Collected = Data.define(:builds)

  def test_two_versions_on_one_build_refuse_to_compare
    error = assert_raises(RuntimeError) do
      RESULT.build([], collected(%w[previous /a/kobako.bundle], %w[current /a/kobako.bundle]), [])
    end

    assert_match(/both versions loaded/, error.message,
                 "two versions loading one native extension must stop the session instead of passing every row")
  end

  def test_a_result_names_each_build_without_a_path_from_its_machine
    versions = RESULT.build([], collected(%w[current /a/kobako.bundle]), [], {}, { "current" => "digest" })["versions"]

    assert_equal({ "version" => "0.33.0", "revision" => "abc", "source" => "digest" }, versions["current"],
                 "a result must name each version's build and source, and keep no path from the machine it ran on")
  end
end
