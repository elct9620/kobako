# frozen_string_literal: true

# Rake tasks proving a test's green: the tests a change touched, run many
# times at once on this host and on Linux. Not part of the release gate
# (+rake default+); a push runs them through the hook `rake hooks:install`
# registers.

require_relative "support/soak"
require_relative "support/soak/container"

# Where a failed run's output is kept; the container is handed its own.
SOAK_LOGS = ENV.fetch("SOAK_LOGS", File.join(Soak::ROOT, "tmp", "soak", "host")).freeze
# How long a push waits for its soak, the host's and Linux's together.
SOAK_PUSH_LIMIT = 120

def soak_paths(args)
  named = [args[:files], *args.extras].compact.flat_map(&:split)
  named.empty? ? Soak.changed(ENV.fetch("SOAK_BASE", "origin/main")) : named
end

def soak_report(outcome)
  puts "[soak] #{outcome.runs} runs, #{outcome.failures.size} failed"
  outcome.failures.each { |log| puts "[soak] failed: #{log}", File.readlines(log).last(30).join }
  outcome.unfinished.each { |label| puts "[soak] no run of #{label} ended in time" }
end

# The oracles are built first when a Ruby test may drive one, as for the
# suite: a run's budget is for the test, and copies building one at once
# re-link what another spawns.
def soak_here(paths, budget)
  targets = Soak.targets(paths)
  return puts("[soak] no test among the files named") || true if targets.empty?

  Rake::Task["test:oracles"].invoke if Soak.ruby_tests_among?(paths)
  outcome = Soak.run(targets, budget:, logs: SOAK_LOGS, runs: Integer(ENV.fetch("SOAK_RUNS", Soak::RUNS)))
  soak_report(outcome)
  outcome.held?
end

namespace :test do
  desc "Run the tests changed since origin/main (or [files]) many times at once, for SOAK_BUDGET seconds"
  task :soak, [:files] do |_task, args|
    abort "[soak] a test failed under load" unless soak_here(soak_paths(args), Float(ENV.fetch("SOAK_BUDGET", "60")))
  end

  namespace :soak do
    desc "The same soak in a Linux container"
    task :linux, [:files] do |_task, args|
      abort "[soak] docker is not running" unless Soak::Container.available?

      sh(*Soak::Container.build, out: File::NULL)
      sh(*Soak::Container.soak(soak_paths(args), budget: ENV.fetch("SOAK_BUDGET", "60")))
    end

    # A push holds for a test that failed, never for a soak that ran long:
    # the limit keeps the wait short, and CI runs what it cut off.
    desc "Soak what a push changed, here and on Linux, within #{SOAK_PUSH_LIMIT} seconds"
    task :push do
      paths = Soak.changed(ENV.fetch("SOAK_BASE", "origin/main"))
      next unless Soak.tests_among?(paths)

      ends = Soak.clock + SOAK_PUSH_LIMIT
      linux = soak_on_linux(paths)
      held = soak_here(paths, SOAK_PUSH_LIMIT / 2)
      held &&= soak_linux_held?(linux, ends)
      abort "[soak] a test failed under load; the push is held" unless held
    end
  end
end

# The container's soak, started beside the host's so both fit one limit;
# +nil+ where docker does not run. It stops with this process, so a push the
# host's soak holds, or one interrupted, leaves nothing loading the machine.
def soak_on_linux(paths)
  return puts("[soak] docker is not running; Linux is left to CI") unless Soak::Container.available?
  return puts("[soak] the Linux image did not build; Linux is left to CI") unless
    system(*Soak::Container.build, out: File::NULL)

  at_exit { Soak::Container.stop }
  Process.spawn(*Soak::Container.soak(paths, budget: SOAK_PUSH_LIMIT / 4))
end

def soak_linux_held?(pid, ends)
  return true unless pid

  until Process.wait(pid, Process::WNOHANG)
    next sleep(0.1) if Soak.clock < ends

    Soak::Container.stop
    Process.wait(pid)
    puts "[soak] Linux ran past #{SOAK_PUSH_LIMIT} s and is left to CI"
    return true
  end
  Process.last_status.success?
end
