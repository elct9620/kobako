# frozen_string_literal: true

# Rake tasks proving a test's green: the tests a change touched, run many
# times at once on this host or on Linux. Not part of the release gate
# (+rake default+); a push runs them through the hook `rake hooks:install`
# registers, and CI for a pull request on the hosts a push does not reach.

require_relative "support/soak"
require_relative "support/soak/container"

# Where a failed run's output is kept; the container is handed its own.
SOAK_LOGS = ENV.fetch("SOAK_LOGS", File.join(Soak::ROOT, "tmp", "soak", "host")).freeze

def soak_paths(args)
  paths = [args[:files], *args.extras].compact.flat_map(&:split)
  paths.empty? ? Soak.changed_files(ENV.fetch("SOAK_BASE", "origin/main")) : paths
end

def soak_report(outcome)
  puts "[soak] #{outcome.runs} runs, #{outcome.failures.size} failed"
  outcome.failures.each { |log| puts "[soak] failed: #{log}", File.readlines(log).last(30).join }
  outcome.unfinished.each { |label| puts "[soak] no run of #{label} ended in time" }
end

# The oracles are built first when a Ruby test may drive one, as for the
# suite: a run's budget is for the test, and copies building one at once
# re-link what another spawns. +nil+ where +paths+ name no test.
def soak_here(paths, budget)
  targets = Soak.targets(paths)
  return puts("[soak] no test among the files named") if targets.empty?

  Rake::Task["test:oracles"].invoke if Soak.ruby_tests_among?(paths)
  outcome = Soak.run(targets, budget:, logs: SOAK_LOGS, runs: Integer(ENV.fetch("SOAK_RUNS", Soak::RUNS)))
  soak_report(outcome)
  outcome
end

namespace :test do
  desc "Run the tests changed since origin/main (or [files]) many times at once, for SOAK_BUDGET seconds"
  task :soak, [:files] do |_task, args|
    outcome = soak_here(soak_paths(args), Float(ENV.fetch("SOAK_BUDGET", "60")))
    abort "[soak] a test failed under load, or never ended in time" unless outcome.nil? || outcome.held?
  end

  namespace :soak do
    desc "The same soak in a Linux container"
    task :linux, [:files] do |_task, args|
      abort "[soak] docker is not running" unless Soak::Container.available?

      sh(*Soak::Container.build, out: File::NULL)
      sh(*Soak::Container.soak(soak_paths(args), budget: ENV.fetch("SOAK_BUDGET", "60")))
    end

    # It holds for a test that failed, never for one no run of which ended:
    # a change may touch more tests than the budget runs once. The budget is
    # short by default, as the remote closes a push's connection left idle.
    desc "Soak what a push changed on this host for SOAK_BUDGET seconds, holding only for a failure"
    task :push do
      paths = Soak.changed_files(ENV.fetch("SOAK_BASE", "origin/main"))
      outcome = soak_here(paths, Float(ENV.fetch("SOAK_BUDGET", "30")))
      abort "[soak] a test failed under load" unless outcome.nil? || outcome.failures.empty?
    end
  end
end
