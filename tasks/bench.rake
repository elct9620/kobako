# frozen_string_literal: true

# Rake tasks driving the benchmark in benchmark/, which measures the
# working tree and gates on its counts against the previous release's
# committed result; when the machine has changed since, the two versions
# run side by side in one session instead. Each task holds the
# run-in-progress lock, so the Stop-hook gate defers while it measures.

require_relative "../benchmark/lock"
require_relative "support/suites"

benchmark = File.expand_path("../benchmark", __dir__)

desc "Run every benchmark row on the working tree, judge it against the newest result committed, the " \
     "previous release's (or the one at [previous], a git ref), write benchmark/results.json, and print the gate."
task :bench, [:previous] do |_task, args|
  require_relative "../benchmark/baseline"
  require_relative "../benchmark/terminal"

  bench = Kobako::Bench
  result = bench::Lock.hold { bench::Baseline.session(args[:previous] || "HEAD") }
  File.write(File.join(benchmark, "results.json"), "#{JSON.pretty_generate(result)}\n")
  puts bench::Terminal.lines(result)
end

namespace :bench do
  desc "Run the benchmark's own tests (not in release gate)"
  task test: "test:oracles" do
    Suites.run(Suites::BENCH.directories)
  end

  desc "Run every benchmark row on the previous release (or [previous], a git ref) and the working tree side " \
       "by side in one session, for a machine the stored result did not run on; write benchmark/results.json."
  task :ab, [:previous] do |_task, args|
    require_relative "../benchmark/build"
    require_relative "../benchmark/driver"
    require_relative "../benchmark/terminal"

    bench = Kobako::Bench
    previous = args[:previous] || bench::Build.previous_release
    result = bench::Lock.hold do
      roots = { "previous" => previous && bench::Build.revision(previous), "current" => bench::Build.current }
      bench::Driver.new(roots: roots.compact).call
    end
    File.write(File.join(benchmark, "results.json"), "#{JSON.pretty_generate(result)}\n")
    puts bench::Terminal.lines(result)
  end

  desc "Write benchmark/README.md, benchmark/RESULTS.md, and README.md's summary from benchmark/results.json, " \
       "keeping RESULTS.md's Release Changes section."
  task :readme do
    require "json"
    require_relative "../benchmark/report"
    require_relative "../benchmark/ledger"

    bench = Kobako::Bench
    Dir[bench::ROWS].each { |file| require file }
    result = JSON.parse(File.read(File.join(benchmark, "results.json")))
    bench::Report.write(result, File.join(benchmark, "README.md"))
    bench::Ledger.write(result, File.join(benchmark, "RESULTS.md"))
    bench::Report.quote(result, File.expand_path("../README.md", __dir__))
  end

  desc "Run the benchmark rows [ids], separated by spaces, again as benchmark/results.json was measured, and merge " \
       "them into it; refused unless the machine and the builds are the ones it measured."
  task :rerun, [:ids] do |_task, args|
    require "json"
    require_relative "../benchmark/baseline"
    require_relative "../benchmark/merge"
    require_relative "../benchmark/terminal"

    bench = Kobako::Bench
    path = File.join(benchmark, "results.json")
    result = JSON.parse(File.read(path))
    ids = args.fetch(:ids).split
    rerun = bench::Lock.hold do
      if result["method"].key?("baseline")
        bench::Baseline.session(result["method"]["baseline"], rows: ids)
      else
        previous = result["versions"]["previous"]&.fetch("revision")
        roots = { "previous" => previous && bench::Build.revision(previous), "current" => bench::Build.current }
        bench::Driver.new(roots: roots.compact, rows: ids).call
      end
    end
    File.write(path, "#{JSON.pretty_generate(bench::Merge.into(result, rerun))}\n")
    puts bench::Terminal.lines(rerun)
  end

  desc "Run one benchmark row on the working tree alone and print what it measured."
  task :row, [:id] do |_task, args|
    require_relative "../benchmark/build"
    require_relative "../benchmark/driver"
    require_relative "../benchmark/terminal"

    bench = Kobako::Bench
    result = bench::Lock.hold do
      bench::Driver.new(roots: { "current" => bench::Build.current }, rows: [args.fetch(:id)]).call
    end
    puts bench::Terminal.lines(result)
  end

  desc "Run the attribution tool [name] in benchmark/tools/ on the working tree alone and print what it measured."
  task :tool, [:name] do |_task, args|
    require_relative "../benchmark/build"
    require_relative "../benchmark/driver"
    require_relative "../benchmark/terminal"

    bench = Kobako::Bench
    name = args.fetch(:name)
    tool = bench.tool_file(name)
    require tool
    result = bench::Lock.hold do
      bench::Driver.new(roots: { "current" => bench::Build.current }, requires: [tool],
                        rows: bench.tool_rows(name)).call
    end
    puts bench::Terminal.lines(result)
  end
end
