# frozen_string_literal: true

require "json"
require "optparse"

module Kobako
  module Bench
    module V2
      # One worker process: loads the kobako built under +root+, runs the rows
      # its mode names, and writes what it measured, with which build it
      # loaded, to +out+. Each version runs in workers of its own, as one
      # process cannot load two.
      class Worker
        ROWS = File.join(__dir__, "rows", "**", "*.rb")

        def self.parse(argv)
          options = { rows: [], requires: [] }
          OptionParser.new do |parser|
            %i[root mode out].each { |key| parser.on("--#{key} VALUE") { |value| options[key] = value } }
            parser.on("--row ID") { |id| options[:rows] << id }
            parser.on("--require FILE") { |file| options[:requires] << file }
          end.parse!(argv)
          new(**options)
        end

        # +rows+ names the rows to run by id.
        def initialize(root:, mode:, out:, rows:, requires:)
          @root = root
          @mode = mode
          @out = out
          @rows = rows
          @requires = requires
        end

        def call
          $LOAD_PATH.unshift(File.join(@root, "lib"))
          require "kobako"
          require_relative "registry"
          require_relative "measure"
          [*Dir[ROWS], *@requires].each { |file| require File.expand_path(file) }
          File.write(@out, JSON.generate({ "build" => build, "rows" => rows }))
        end

        private

        def rows
          case @mode
          when "shared" then measure(named.reject(&:alone?)) { |row| Measure.shared(row) }
          when "alone" then measure(named.select(&:alone?)) { |row| Measure.alone(row) }
          when "prime" then prime
          else raise ArgumentError, "unknown mode #{@mode}"
          end
        end

        def named = @rows.map { |id| V2.fetch_row(id) }

        # Fill the on-disk cache a primed row's workers share, measuring
        # nothing.
        def prime
          Kobako::Sandbox.new.eval("nil")
          {}
        end

        # Each row this build can run, by id, to what it measured, or to the
        # error it raised.
        def measure(rows)
          rows.select { |row| row.runs_on?(Kobako::VERSION) }.to_h do |row|
            [row.id, yield(row)]
          rescue StandardError => e
            [row.id, { "error" => "#{e.class}: #{e.message}" }]
          end
        end

        # Which build this worker loaded: its version for display, the native
        # extension's path that tells two builds apart, and the revision and
        # wasmtime it was built from.
        def build
          {
            "version" => Kobako::VERSION,
            "bundle" => File.realpath($LOADED_FEATURES.grep(%r{/kobako/kobako\.(bundle|so)\z}).first),
            "revision" => IO.popen(["git", "-C", @root, "rev-parse", "HEAD"], &:read).strip,
            "wasmtime" => File.read(File.join(@root, "Cargo.lock"))[/name = "wasmtime"\nversion = "([^"]+)"/, 1]
          }
        end
      end
    end
  end
end

Kobako::Bench::V2::Worker.parse(ARGV).call if $PROGRAM_NAME == __FILE__
