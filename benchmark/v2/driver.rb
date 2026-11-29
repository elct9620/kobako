# frozen_string_literal: true

require "bundler"
require "json"
require "rbconfig"
require "tmpdir"

require_relative "fingerprint"
require_relative "registry"
require_relative "result"
require_relative "worker"

module Kobako
  module Bench
    module V2
      # One session over built versions, +roots+ mapping +"previous"+, when
      # there is one, and +"current"+ to where each was built: starts their
      # workers in turn +starts+ times (previous then current, then the other
      # way round), and merges what they measured into one result.
      class Driver
        WORKER = File.join(__dir__, "worker.rb")

        # What one version's workers reported over a session: the build each
        # start loaded, and each row's samples by id.
        Collected = Struct.new(:builds, :rows) do
          def add(output)
            builds << output["build"]
            output["rows"].each { |id, sample| (rows[id] ||= []) << sample }
          end
        end

        def initialize(roots:, rows: nil, starts: 7, requires: [])
          @roots = roots
          @only = rows
          @starts = starts
          @requires = requires.map { |file| File.expand_path(file) }
          [*Dir[Worker::ROWS], *@requires].each { |file| require file }
        end

        def call
          loads = [Fingerprint.load_average]
          collected = Dir.mktmpdir("kobako-bench") { |dir| alternate(dir) }
          loads << Fingerprint.load_average
          Result.build(rows, collected, loads)
        end

        private

        def rows = V2.rows.select { |row| @only.nil? || @only.include?(row.id) }

        def alternate(dir)
          @dir = dir
          labels = @roots.keys
          @caches = @roots.to_h { |label, root| [label, primed_cache(root, label)] }
          collected = labels.to_h { |label| [label, Collected.new([], {})] }
          @starts.times { |start| run_start(start.even? ? labels : labels.reverse, collected) }
          collected
        end

        # One start of every worker, the versions taken in +order+.
        def run_start(order, collected)
          order.each { |label| run_shared(@roots[label], collected[label]) }
          rows.select(&:alone?).product(order).each do |row, label|
            run_alone(row, @roots[label], @caches[label], collected[label])
          end
        end

        def run_shared(root, collected)
          shared = rows.reject(&:alone?).map(&:id)
          collected.add(spawn(root, "shared", rows: shared)) unless shared.empty?
        end

        def run_alone(row, root, primed, collected)
          cache = row.cache == :primed ? primed : Dir.mktmpdir("cache", @dir)
          collected.add(spawn(root, "alone", rows: [row.id], cache: cache))
        end

        def primed_cache(root, label)
          cache = File.join(@dir, "#{label}-primed")
          spawn(root, "prime", cache: cache)
          cache
        end

        # Start one worker on +root+, under the gems +root+'s own lock file
        # resolves, and answer what it wrote.
        def spawn(root, mode, rows: [], cache: nil)
          out = File.join(@dir, "worker.json")
          env = { "BUNDLE_GEMFILE" => File.join(root, "Gemfile"), "XDG_CACHE_HOME" => cache }.compact
          arguments = ["--root", root, "--mode", mode, "--out", out, *rows.flat_map { |id| ["--row", id] },
                       *@requires.flat_map { |file| ["--require", file] }]
          Bundler.with_unbundled_env do
            system(env, RbConfig.ruby, "-rbundler/setup", WORKER, *arguments, exception: true)
          end
          JSON.parse(File.read(out))
        end
      end
    end
  end
end
