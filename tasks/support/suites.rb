# frozen_string_literal: true

# Which tests +rake test+ runs, and which are extra suites, not run by
# default: those that hold only at an extreme, or judge the benchmark rather
# than the gem, cost every run more than most changes can break. Each extra
# suite is a rake task of its own. A push and a pull request run those a
# change affects; the end of a Claude Code turn, which comes far more often,
# only those whose own tests changed, as +rake test+ never runs them.
module Suites
  ROOT = File.expand_path("../..", __dir__)

  # An extra suite: its rake task, the test directories it runs, and the paths
  # whose change it answers for.
  ExtraSuite = Data.define(:task, :directories, :paths) do
    def affected_by?(files) = files.any? { |file| file.start_with?(*paths) }
    def changed_by?(files) = files.any? { |file| file.start_with?(*directories) }
  end

  # The fuzz tests run in +rake test+ too, for fewer iterations.
  STRESS = ExtraSuite.new(task: "test:stress", directories: %w[test/stress/ test/fuzz/],
                          paths: %w[crates/ ext/ wasm/ lib/ test/stress/ test/fuzz/ test/support/ test/fixtures/])
  BENCH = ExtraSuite.new(task: "bench:test", directories: %w[test/benchmark/],
                         paths: %w[benchmark/ tasks/ test/benchmark/])
  EXTRA = [STRESS, BENCH].freeze

  # How many values a fuzz test tries in the extra suite.
  FUZZ_ITERATIONS = "1000"

  module_function

  # The directories +rake test+ runs. A new one is among them until an
  # extra suite names it, so none is left out by being forgotten.
  def default_directories(root: ROOT)
    Dir.glob("test/*/", base: root).sort - %w[test/stress/ test/benchmark/]
  end

  # The rake tasks of the extra suites a change to +files+ affects.
  def affected_tasks(files) = EXTRA.select { |suite| suite.affected_by?(files) }.map(&:task)

  # The rake tasks of the extra suites with a test of their own among +files+.
  def changed_tasks(files) = EXTRA.select { |suite| suite.changed_by?(files) }.map(&:task)

  # Run every test file in +directories+, one process per available CPU. The
  # tests share process-wide state no Thread can split, as a run's GVL turns,
  # a fork, or the GC, so each process runs its share of the files one at a
  # time. parallel_test finds the files itself, as naming every one would pass
  # Windows' command-line limit, by a pattern holding none of the characters
  # cmd.exe reads as its own, as `^`. Each process keeps the RUBYOPT `bundle
  # exec` set, so the Gemfile's bundle still decides which gems it loads. A
  # run that selected no file fails, as passing it would report a suite that
  # checked nothing.
  def run(directories, env: {})
    rubyopt = [ENV.fetch("RUBYOPT", nil), "-w -Ilib -Itest -I."].compact.join(" ")
    command = ["parallel_test", *directories, "--type", "test", "--suffix", '/test_\w+\.rb$']
    file_count = IO.popen({ "RUBYOPT" => rubyopt, **env }, command, err: %i[child out]) { |output| echo(output) }
    raise "parallel_test exited with #{Process.last_status.exitstatus}" unless Process.last_status.success?
    raise "parallel_test selected no test file" if file_count.zero?
  end

  # Print +output+ as it comes, and answer how many test files it names.
  def echo(output)
    output.each_line.filter_map do |line|
      print line
      line[/\A\d+ process(?:es)? for (\d+) tests?,/, 1]&.to_i
    end.sum
  end
end
