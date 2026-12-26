# frozen_string_literal: true

require "bundler"
require "io/wait"
require "json"
require "rbconfig"
require "tmpdir"

require_relative "build"
require_relative "fingerprint"
require_relative "load"
require_relative "registry"
require_relative "result"
require_relative "timing"

module Kobako
  module Bench
    # One session over built versions, +roots+ mapping +"previous"+, when
    # there is one, and +"current"+ to where each was built: starts their
    # workers in turn +starts+ times (previous then current, then the other
    # way round), and merges what they measured into one result. Each row a
    # worker starts is reported on standard error, and a worker that starts none
    # for +stall+ seconds is stopped, failing the session.
    class Driver
      WORKER = File.join(__dir__, "worker.rb")
      # Longer than any row takes, so a worker this quiet is hung.
      STALL = 300
      # How often each version's workers start: benchstat's customary
      # count, so two releases' medians can be told apart.
      STARTS = 10

      # What one version's workers reported over a session: the build each
      # start loaded, and each row's samples by id.
      Collected = Struct.new(:builds, :rows) do
        def add(output)
          builds << output["build"]
          output["rows"].each { |id, sample| (rows[id] ||= []) << sample }
        end
      end

      # +rows+ names the rows to run by id, every registered row when +nil+;
      # an id no row has is refused before any worker starts. +pace+ may set
      # +:stall+, the seconds a row may take, past its wait, before its worker
      # is taken as hung, +:run_duration+, the seconds a sample runs at least,
      # +:wait+, the seconds a row waits at most for the load to fall, and
      # +:attempts+, how often a loaded sample is taken.
      def initialize(roots:, rows: nil, starts: STARTS, requires: [], pace: {})
        @roots = roots
        @starts = starts
        @pace = { run_duration: Timing.run_duration, wait: Load.wait, stall: STALL, **pace }
        @requires = requires.map { |file| File.expand_path(file) }
        [*Dir[ROWS], *@requires].each { |file| require file }
        @rows = rows ? rows.map { |id| Bench.fetch_row(id) } : Bench.rows
      end

      def call
        loads = [Fingerprint.load_average]
        collected = Dir.mktmpdir("kobako-bench") { |dir| alternate(dir) }
        loads << Fingerprint.load_average
        sources = @roots.transform_values { |root| Build.source(root) }
        Result.build(rows, collected, loads, { "starts" => @starts, "run_duration" => @pace[:run_duration] }, sources)
      end

      private

      attr_reader :rows

      def alternate(dir)
        @dir = dir
        labels = @roots.keys
        collected = labels.to_h { |label| [label, Collected.new([], {})] }
        @caches = @roots.to_h { |label, root| [label, primed_cache(root, label, collected[label])] }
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
        collected.add(spawn(root, "alone", rows: [row.id], cache:))
      end

      # A cache directory one worker of +label+'s version filled; that
      # worker's build is recorded too, so a session with no row still
      # names what it loaded.
      def primed_cache(root, label, collected)
        cache = File.join(@dir, "#{label}-primed")
        collected.add(spawn(root, "prime", cache:))
        cache
      end

      # The pace each worker takes, as the environment it reads it from.
      def pacing
        { "KOBAKO_BENCH_RUN_DURATION" => @pace[:run_duration], "KOBAKO_BENCH_WAIT" => @pace[:wait],
          "KOBAKO_BENCH_ATTEMPTS" => @pace[:attempts] }
          .compact.transform_values(&:to_s)
      end

      # Start one worker on +root+, under the gems +root+'s own lock file
      # resolves, and answer what it wrote.
      def spawn(root, mode, rows: [], cache: nil)
        out = File.join(@dir, "worker.json")
        env = { "BUNDLE_GEMFILE" => File.join(root, "Gemfile"), "XDG_CACHE_HOME" => cache, **pacing }.compact
        arguments = ["--root", root, "--mode", mode, "--out", out, *rows.flat_map { |id| ["--row", id] },
                     *@requires.flat_map { |file| ["--require", file] }]
        run(env, arguments, "#{@roots.key(root)} #{mode}", mode == "prime" ? STALL : @pace.values_at(:stall, :wait).sum)
        JSON.parse(File.read(out))
      end

      # Run one worker with +env+ and +arguments+, following it as +label+
      # and taking it as hung once silent for +stall+ seconds. A priming
      # worker runs no row and is silent while it compiles, however long a
      # loaded machine takes, so only STALL bounds it.
      def run(env, arguments, label, stall)
        IO.pipe do |reader, writer|
          pid = Bundler.with_unbundled_env do
            Process.spawn(env, RbConfig.ruby, "-rbundler/setup", WORKER, *arguments, out: writer)
          end
          writer.close
          follow(pid, reader, label, stall)
        end
      end

      # Report each row the worker +pid+ starts, as it names them on
      # +reader+, until it ends; one that names none for +stall+ seconds is
      # hung, and is killed.
      def follow(pid, reader, label, stall)
        row = "its start"
        while reader.wait_readable(stall)
          line = reader.gets or return finish(pid, label)
          row = line.chomp
          warn "[bench] #{label} #{row}"
        end
        Process.kill(:KILL, pid)
        Process.wait(pid)
        raise "the #{label} worker was silent for #{stall}s in #{row}; " \
              "rake bench:row[#{row}] runs it alone to see where it waits"
      end

      def finish(pid, label)
        _, status = Process.wait2(pid)
        raise "the #{label} worker failed: #{status}" unless status.success?
      end
    end
  end
end
