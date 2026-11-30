# frozen_string_literal: true

# Rake tasks driving the benchmark in benchmark/, which runs the previous
# release beside the working tree in one session and gates on the counts
# the two share. Each task holds the run-in-progress lock, so the Stop-hook
# gate defers while it measures.

require_relative "../benchmark/lock"

benchmark = File.expand_path("../benchmark", __dir__)

desc "Run every benchmark row against the previous release (or [previous], a git ref), " \
     "write benchmark/results.json, and print the gate."
task :bench, [:previous] do |_task, args|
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

namespace :bench do
  desc "Write benchmark/README.md from benchmark/results.json, keeping its Release Changes section."
  task :readme do
    require "json"
    require_relative "../benchmark/report"

    bench = Kobako::Bench
    Dir[bench::ROWS].each { |file| require file }
    result = JSON.parse(File.read(File.join(benchmark, "results.json")))
    bench::Report.write(result, File.join(benchmark, "README.md"))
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
