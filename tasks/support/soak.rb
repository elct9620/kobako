# frozen_string_literal: true

require "etc"
require "fileutils"
require "json"
require "open3"
require "rbconfig"

# Runs a few tests many times at once, so a verdict that rests on a quiet
# machine fails before it lands. Backs +rake test:soak+.
module Soak
  ROOT = File.expand_path("../..", __dir__)

  # One test to repeat: the command that runs it, the directory it runs in,
  # and the name a report shows.
  Target = Data.define(:label, :command, :directory)

  # What a soak saw: how many runs ended, where each failed run's output is
  # kept, and the targets no run of which ended in time.
  Outcome = Data.define(:runs, :failures, :unfinished) do
    def held? = failures.empty? && unfinished.empty?
  end

  RUBY_TEST = %r{\Atest/.+/test_\w+\.rb\z}
  # A Rust source file of a host crate or the ext, with the manifest of the
  # workspace that builds it.
  RUST_SOURCES = {
    %r{\A(?<crate>crates/(?<package>[^/]+))/src/(?<module>.+)\.rs\z} => "crates/Cargo.toml",
    %r{\A(?<crate>ext/(?<package>kobako))/src/(?<module>.+)\.rs\z} => "Cargo.toml"
  }.freeze
  # What the suites leave out on Windows, so a soak there does too.
  NOT_ON_WINDOWS = %w[test/benchmark/ ext/].freeze

  module_function

  # The files that differ from +base+, committed or not, with the new ones
  # Git does not yet track. A file deleted or moved away is among them, as
  # what it took with it is a change too.
  def changed_files(base, root: ROOT)
    diff_files = git(root, "diff", "--name-only", "--no-renames", base)
    untracked_files = git(root, "ls-files", "--others", "--exclude-standard")
    (diff_files + untracked_files).uniq
  end

  def git(root, *arguments)
    output, status = Open3.capture2("git", "-C", root, *arguments)
    raise "git #{arguments.first} failed" unless status.success?

    output.lines(chomp: true)
  end

  # Whether any of +paths+ names a test, asked before anything is built.
  def tests_among?(paths)
    ruby_tests_among?(paths) || paths.any? { |path| RUST_SOURCES.each_key.any? { |pattern| pattern.match?(path) } }
  end

  # Whether any of +paths+ names a Ruby test, the only kind that drives an
  # oracle.
  def ruby_tests_among?(paths)
    paths.any? { |path| path.match?(RUBY_TEST) }
  end

  # The tests +paths+ name: each Ruby test file, and the tests of each Rust
  # module, whose test binary cargo builds here. Any other path names none.
  def targets(paths, root: ROOT, windows: Gem.win_platform?)
    paths = paths.reject { |path| path.start_with?(*NOT_ON_WINDOWS) } if windows
    paths.filter_map { |path| ruby_target(path, root) || rust_target(path, root) }.uniq
  end

  def ruby_target(path, root)
    return unless path.match?(RUBY_TEST) && File.exist?(File.join(root, path))

    Target.new(label: path, command: [RbConfig.ruby, "-w", "-Ilib", "-Itest", "-I.", path], directory: root)
  end

  def rust_target(path, root)
    return unless File.exist?(File.join(root, path))

    RUST_SOURCES.each do |pattern, manifest|
      next unless (match = pattern.match(path))
      # A crate that builds only a binary has no unit-test binary to repeat.
      next unless File.exist?(File.join(root, match[:crate], "src/lib.rs"))

      filter = rust_filter(match[:module])
      binary = rust_test_binary(match[:package], File.join(root, manifest))
      return Target.new(label: path, command: [binary, *filter], directory: File.join(root, match[:crate]))
    end
    nil
  end

  # The test filter naming a module's tests: a crate's root file names every
  # test, and a +mod.rs+ names its directory.
  def rust_filter(source)
    names = source.split("/") - %w[lib mod]
    names.empty? ? [] : ["#{names.join("::")}::"]
  end

  # The unit-test binary of +package+, built once however many of its
  # modules are soaked.
  def rust_test_binary(package, manifest)
    @rust_test_binaries ||= {}
    @rust_test_binaries[[package, manifest]] ||= begin
      output, status = Open3.capture2("cargo", "test", "--manifest-path", manifest, "-p", package, "--lib",
                                      "--no-run", "--message-format=json")
      raise "cargo could not build the tests of #{package}" unless status.success?

      output.lines.filter_map { |line| JSON.parse(line)["executable"] if line.start_with?("{") }.last
    end
  end

  # How often each target runs unless told otherwise: enough to meet a
  # failure one run in twenty-five shows, and few enough that the runs
  # themselves leave the host its ports and descriptors.
  RUNS = 100

  # Run +targets+ in turn on +copies+ workers at once, each +runs+ times,
  # for +budget+ seconds at most. A failed run keeps its output under +logs+;
  # a run still going when the time is up is stopped and not counted, and its
  # output stays too, as Windows deletes no file a child of it still holds.
  def run(targets, budget:, logs:, copies: Etc.nprocessors, runs: RUNS)
    FileUtils.rm_rf(logs)
    FileUtils.mkdir_p(logs)
    tally = Tally.new(targets, runs * targets.size)
    ends = clock + budget
    Array.new(copies) { Thread.new { work(tally, ends, logs) } }.each(&:join)
    tally.outcome
  end

  def clock = Process.clock_gettime(Process::CLOCK_MONOTONIC)

  def work(tally, ends, logs)
    while (turn = tally.next_turn) && clock < ends
      target, number = turn
      log = File.join(logs, "#{target.label.tr("/", "-")}.#{number}.log")
      passed = attempt(target, log, ends)
      File.delete(log) if passed
      tally.record(target, passed ? nil : log) unless passed.nil?
    end
  end

  # Whether one run of +target+ passed, or +nil+ for one stopped at +ends+.
  def attempt(target, log, ends)
    group = Gem.win_platform? ? {} : { pgroup: true }
    pid = Process.spawn(*target.command, chdir: target.directory, out: log, err: %i[child out], **group)
    until Process.wait(pid, Process::WNOHANG)
      next sleep(0.01) if clock < ends

      stop(group.empty? ? pid : -pid)
      Process.wait(pid)
      return nil
    end
    Process.last_status.success?
  end

  # Stop the run +target+ names. One that ended as its time ran out has
  # nothing left to stop, which macOS refuses for a group and Linux reports
  # as no process.
  def stop(target)
    Process.kill(:KILL, target)
  rescue Errno::EPERM, Errno::ESRCH
    nil
  end

  # The runs a soak's workers share: whose turn is next, and what each ended
  # as.
  class Tally
    def initialize(targets, limit)
      @targets = targets
      @limit = limit
      @lock = Mutex.new
      @run_count = 0
      @runs_by_target = Hash.new(0)
      @failures = []
    end

    # The next target and the number of its run, or +nil+ once the limit of
    # runs was handed out.
    def next_turn
      @lock.synchronize do
        next if @targets.empty? || (@limit && @run_count >= @limit)

        @run_count += 1
        [@targets[(@run_count - 1) % @targets.size], @run_count]
      end
    end

    def record(target, failure)
      @lock.synchronize do
        @runs_by_target[target] += 1
        @failures << failure if failure
      end
    end

    def outcome
      Outcome.new(runs: @runs_by_target.values.sum, failures: @failures.sort,
                  unfinished: @targets.reject { |target| @runs_by_target.key?(target) }.map(&:label))
    end
  end
end
