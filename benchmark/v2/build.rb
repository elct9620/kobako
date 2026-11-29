# frozen_string_literal: true

require "bundler"
require "fileutils"

module Kobako
  module Bench
    module V2
      # The two builds a session compares. The current one is the working
      # tree; the previous one is a git revision built the same way in a
      # worktree of its own, so the two differ only in their source. A
      # revision's build is kept by its commit and reused while its marker
      # stands.
      module Build
        ROOT = File.expand_path("../..", __dir__)
        BUILDS = File.join(ROOT, "tmp", "bench", "builds")
        # The baseline starts at v0.33, the first release whose runs record
        # spans, so no older release is a previous version.
        BASELINE = Gem::Version.new("0.33.0")
        STEPS = [%w[bundle install --quiet], %w[bundle exec rake compile wasm:build]].freeze

        module_function

        def current
          run(ROOT, %w[bundle exec rake compile wasm:build])
          ROOT
        end

        # The root of +ref+'s build, built first unless a build of the same
        # commit already finished.
        def revision(ref)
          commit = git("rev-parse", "--verify", "#{ref}^{commit}")
          root = File.join(BUILDS, commit)
          marker = File.join(root, ".bench-built")
          return root if File.exist?(marker)

          checkout(root, commit)
          STEPS.each { |step| run(root, step) }
          File.write(marker, "#{commit}\n")
          root
        end

        # The newest release tag from the baseline on, or +nil+ while none
        # exists.
        def previous_release
          tag = git("tag", "--list", "v*", "--sort=-v:refname").lines.first&.strip
          tag if tag && Gem::Version.new(tag.delete_prefix("v")) >= BASELINE
        end

        # A fresh worktree at +commit+, seeded with the current wasi-sdk so it
        # is not fetched again; the build re-vendors it if the pins differ.
        def checkout(root, commit)
          FileUtils.rm_rf(root)
          git("worktree", "add", "--detach", "--force", root, commit)
          sdk = File.join(ROOT, "vendor", "wasi-sdk")
          return unless Dir.exist?(sdk)

          FileUtils.mkdir_p(File.join(root, "vendor"))
          copy(sdk, File.join(root, "vendor"))
        end

        # Copy +source+ into +directory+, as a copy-on-write clone where the
        # system cp makes one.
        def copy(source, directory)
          return FileUtils.cp_r(source, directory) unless RUBY_PLATFORM.include?("darwin")

          system("/bin/cp", "-cR", source, directory, exception: true)
        end

        def run(root, command)
          Bundler.with_unbundled_env do
            system({ "BUNDLE_GEMFILE" => File.join(root, "Gemfile") }, *command, chdir: root, exception: true)
          end
        end

        def git(*args)
          IO.popen(["git", "-C", ROOT, *args], &:read).tap do
            raise "git #{args.join(" ")} failed" unless Process.last_status.success?
          end.strip
        end
      end
    end
  end
end
