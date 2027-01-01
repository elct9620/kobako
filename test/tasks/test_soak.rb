# frozen_string_literal: true

require "test_helper"
require "rbconfig"
require "tmpdir"

require_relative "../../tasks/support/soak"

# Unit coverage for the soak behind +rake test:soak+: which tests a path
# names, and what repeated runs of them report. The runs here are small Ruby
# commands, so the cases hold whatever the real tests do.
class KobakoSoakTest < Minitest::Test
  # Far past any slowdown; every case ends on its count of runs instead.
  BACKSTOP = 60

  def test_a_ruby_test_file_names_itself
    target = Soak.targets(["test/tasks/test_soak.rb"]).first

    assert_equal "test/tasks/test_soak.rb", target.label,
                 "rake test:soak given a Ruby test file must soak that file"
    assert_equal "test/tasks/test_soak.rb", target.command.last,
                 "rake test:soak must run a Ruby test file as the file itself"
  end

  def test_a_path_that_is_no_test_names_none
    assert_empty Soak.targets(%w[lib/kobako.rb test/support/handshake.rb test/tasks/test_gone.rb README.md]),
                 "rake test:soak given no test file, or one that is gone, must soak nothing"
  end

  def test_a_crate_that_builds_only_a_binary_names_none
    assert_empty Soak.targets(%w[crates/kobako-parity/src/main.rs crates/kobako-parity/src/frame.rs]),
                 "rake test:soak given a source file of a crate with no library must soak nothing, " \
                 "as it has no unit tests to build"
  end

  def test_what_the_suites_leave_out_on_windows_names_none_there
    file = Dir.glob("test/benchmark/**/test_*.rb", base: Soak::ROOT).first

    assert_empty Soak.targets([file, "ext/kobako/src/lib.rs"], windows: true),
                 "rake test:soak on Windows given a test the suites leave out there must soak nothing"
    assert_equal [file], Soak.targets([file], windows: false).map(&:label),
                 "rake test:soak elsewhere given the same test must soak it"
  end

  def test_a_rust_module_names_its_own_tests
    assert_equal [["net::tcp::"], ["vfs::"], []], %w[net/tcp vfs/mod lib].map { |source| Soak.rust_filter(source) },
                 "rake test:soak given a Rust source file must run that module's tests, and a crate's root file all"
  end

  def test_every_run_that_fails_keeps_its_output
    outcome = soak(command("warn 'broke'; exit 1"), command("exit 0"), runs: 3)

    assert_equal [6, 3], [outcome.runs, outcome.failures.size],
                 "a soak of two tests, three runs each, one always failing, must report six runs and three failures"
    assert_equal ["broke\n"], outcome.failures.map { |log| File.read(log) }.uniq,
                 "a failed run's output must stay where the report names it"
    refute_predicate outcome, :held?, "a soak holding a failed run must not hold"
  end

  def test_runs_that_all_pass_hold
    outcome = soak(command("exit 0"), runs: 4)

    assert_equal [4, []], [outcome.runs, outcome.failures], "four passing runs must report four runs and no failure"
    assert_predicate outcome, :held?, "a soak whose every run passed must hold"
  end

  # The run sits in a process group of its own, so it ends by itself when this
  # test is stopped before the soak stops it.
  def test_a_test_no_run_of_which_ended_is_named
    script = "sleep #{BACKSTOP}"
    outcome = soak(command(script), runs: 1, budget: 0.2)

    assert_equal [script], outcome.unfinished, "a test still running when the time is up must be named as unfinished"
    refute_predicate outcome, :held?, "a soak that saw no run of a test end must not hold"
  end

  # The run's group holds only a process that ended and was not waited for,
  # which is what a run ending as its time runs out leaves.
  def test_a_run_that_ended_as_its_time_ran_out_is_stopped_quietly
    skip "Windows has no process groups" if Gem.win_platform?

    pid = Process.spawn(RbConfig.ruby, "-e", "", pgroup: true)
    ends = Soak.clock + BACKSTOP
    sleep 0.01 until `ps -o stat= -p #{pid}`.start_with?("Z") || Soak.clock > ends

    Soak.stop(-pid)

    pass "stopping a run whose every process already ended must raise nothing"
  ensure
    Process.wait(pid) if pid
  end

  private

  def command(script) = Soak::Target.new(label: script, command: [RbConfig.ruby, "-e", script], directory: Dir.pwd)

  def soak(*targets, runs:, budget: BACKSTOP)
    @logs = Dir.mktmpdir("kobako-soak")
    Soak.run(targets, budget:, logs: @logs, copies: 2, runs:)
  end

  def teardown
    FileUtils.rm_rf(@logs) if @logs
    super
  end
end
