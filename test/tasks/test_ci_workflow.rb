# frozen_string_literal: true

require "test_helper"
require "yaml"

# Holds the one check a pull request must pass to every job of the workflow.
class KobakoCiWorkflowTest < Minitest::Test
  JOBS = YAML.load_file(TestPaths.source(".github", "workflows", "main.yml")).fetch("jobs").freeze

  def test_the_required_check_waits_for_every_job
    assert_equal (JOBS.keys - ["status"]).sort, JOBS.dig("status", "needs").sort,
                 "CI Status must need every other job in main.yml, or one could fail and the change still merge"
  end
end
