# frozen_string_literal: true

# Git hooks this repository keeps, registered as Git's config-defined hooks
# (Git 2.54+), so each stands beside any hook a contributor adds instead of
# replacing the hooks directory. A clone opts in once.

namespace :hooks do
  desc "Register the repository's Git hooks in this clone (Git 2.54+): " \
       "a push first runs the Linux-only tests in docker, soaks the tests it changed, " \
       "and runs the extra suites it affects."
  task :install do
    %w[linux-tests soak extra-suites].each do |hook|
      sh "git", "config", "set", "hook.#{hook}.event", "pre-push"
      sh "git", "config", "set", "hook.#{hook}.command", %("$(git rev-parse --show-toplevel)/.githooks/#{hook}.sh")
    end
  end
end
