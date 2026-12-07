# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/build"

# A version is measured against the newest release before it, never
# against itself and never against one older than the baseline.
class KobakoBenchBuildTest < Minitest::Test
  BUILD = Kobako::Bench::Build

  def test_a_released_version_is_measured_against_the_release_before_it
    tags = %w[v0.33.0 v0.34.0 v0.34.1 v0.35.0]

    assert_equal "v0.34.1", BUILD.release_before(tags, Gem::Version.new("0.35.0")),
                 "a version must be measured against the newest release older than itself"
  end

  def test_the_baseline_release_has_no_previous_release
    tags = %w[v0.31.0 v0.32.0 v0.33.0]

    assert_nil BUILD.release_before(tags, Gem::Version.new("0.33.0")),
               "the baseline version must not be measured against itself or a release before the baseline"
  end
end
