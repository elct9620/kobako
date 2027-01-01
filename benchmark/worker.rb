# frozen_string_literal: true

require "json"
require "optparse"

module Kobako
  module Bench
    # One worker process: loads the kobako built under +root+, runs the rows
    # its mode names, and writes what it measured, with which build it
    # loaded, to +out+. Each version runs in workers of its own, as one
    # process cannot load two.
    class Worker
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
        require_relative "load"
        pace
        [*Dir[ROWS], *@requires].each { |file| require File.expand_path(file) }
        File.write(@out, JSON.generate({ "build" => build, "rows" => rows }))
      end

      private

      def rows
        case @mode
        when "shared" then measure(named_rows.reject(&:alone?), Load.attempts) { |row| Measure.shared_sample(row) }
        when "alone" then measure(named_rows.select(&:alone?), 1) { |row| Measure.alone_sample(row) }
        when "prime" then prime
        else raise ArgumentError, "unknown mode #{@mode}"
        end
      end

      def named_rows = @rows.map { |id| Bench.fetch_row(id) }

      # The seconds a sample runs at least and a row waits at most for the
      # load to fall, and how often a loaded sample is taken, when the driver
      # set them.
      def pace
        ENV["KOBAKO_BENCH_RUN_DURATION"]&.then { |value| Timing.run_duration = Float(value) }
        ENV["KOBAKO_BENCH_WAIT"]&.then { |value| Load.wait = Float(value) }
        ENV["KOBAKO_BENCH_ATTEMPTS"]&.then { |value| Load.attempts = Integer(value) }
      end

      # Fill the on-disk cache a primed row's workers share, measuring
      # nothing.
      def prime
        Kobako::Sandbox.new.eval("nil")
        {}
      end

      # Each row this build can run, by id, to what it measured, or to the
      # error it raised, taken +attempts+ times at most.
      def measure(rows, attempts)
        rows.select { |row| row.runs_on?(Kobako::VERSION) }.to_h do |row|
          sample = Load.steady(attempts:) do
            announce(row)
            yield(row)
          end
          [row.id, sample]
        rescue StandardError => e
          [row.id, { "error" => "#{e.class}: #{e.message}" }]
        end
      end

      # Name +row+ to the driver as each take of it starts, after the wait for
      # the load, so the driver times a take apart from the ones before it.
      def announce(row)
        $stdout.puts(row.id)
        $stdout.flush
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

Kobako::Bench::Worker.parse(ARGV).call if $PROGRAM_NAME == __FILE__
