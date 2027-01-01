# frozen_string_literal: true

require "test_helper"
require "tmpdir"

require_relative "../../tasks/support/suites"

# Unit coverage for what +rake test+ runs, and which extra suites a
# change affects.
class KobakoSuitesTest < Minitest::Test
  def test_every_test_directory_belongs_to_a_suite
    directories = Suites.default_directories + Suites::EXTRA.flat_map(&:directories)

    assert_empty Dir.glob("test/*/", base: Suites::ROOT) - directories,
                 "rake test, test:stress, and bench:test must run every directory under test/ between them"
  end

  def test_a_new_test_directory_runs_by_default
    Dir.mktmpdir do |root|
      %w[e2e stress benchmark brand_new].each { |name| FileUtils.mkdir_p(File.join(root, "test", name)) }

      assert_equal %w[test/brand_new/ test/e2e/], Suites.default_directories(root:),
                   "rake test must run a directory no extra suite names, and leave out the stress and benchmark tests"
    end
  end

  def test_the_paths_a_suite_answers_for_exist
    paths = Suites::EXTRA.flat_map { |suite| suite.directories + suite.paths }

    assert_empty paths.reject { |path| File.directory?(File.join(Suites::ROOT, path)) },
                 "a path renamed away must leave the list too, or its suite never runs for it"
  end

  def test_a_change_runs_the_extra_suites_it_affects
    { "crates/kobako-runtime/src/lib.rs" => ["test:stress"], "lib/kobako/sandbox.rb" => ["test:stress"],
      "benchmark/driver.rb" => ["bench:test"], "docs/intent.md" => [], "test/e2e/test_dir_glob.rb" => [] }
      .each do |path, tasks|
        assert_equal tasks, Suites.affected_tasks([path]),
                     "a change to #{path} alone must run #{tasks} beside rake test"
      end
  end

  def test_only_a_suites_own_tests_count_as_changed
    { "test/stress/test_new.rb" => ["test:stress"], "test/benchmark/test_driver.rb" => ["bench:test"],
      "crates/kobako-runtime/src/lib.rs" => [], "benchmark/driver.rb" => [] }.each do |path, tasks|
      assert_equal tasks, Suites.changed_tasks([path]),
                   "the end of a turn that changed #{path} alone must run #{tasks} beside rake test"
    end
  end
end
