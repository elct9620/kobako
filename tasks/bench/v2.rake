# frozen_string_literal: true

# Rake tasks driving the benchmark in benchmark/v2/, which runs the previous
# release beside the working tree in one session and gates on the counts
# the two share. A session holds the same run-in-progress lock as the older
# suite, so the Stop-hook gate defers while either measures.

require_relative "../../benchmark/v2/lock"

namespace :bench do
  desc "Run every row against the previous release (or [previous], a git ref), " \
       "write benchmark/v2/results.json, and print the gate."
  task :v2, [:previous] do |_task, args|
    require_relative "../../benchmark/v2/build"
    require_relative "../../benchmark/v2/driver"
    require_relative "../../benchmark/v2/terminal"

    bench = Kobako::Bench::V2
    previous = args[:previous] || bench::Build.previous_release
    result = Kobako::Bench::V2::Lock.hold do
      roots = { "previous" => previous && bench::Build.revision(previous), "current" => bench::Build.current }
      bench::Driver.new(roots: roots.compact).call
    end
    File.write(File.expand_path("../../benchmark/v2/results.json", __dir__), "#{JSON.pretty_generate(result)}\n")
    puts bench::Terminal.lines(result)
  end

  namespace :v2 do
    desc "Write benchmark/v2/README.md from benchmark/v2/results.json, keeping its Release Changes section."
    task :readme do
      require "json"
      require_relative "../../benchmark/v2/report"

      bench = Kobako::Bench::V2
      Dir[bench::ROWS].each { |file| require file }
      directory = File.expand_path("../../benchmark/v2", __dir__)
      result = JSON.parse(File.read(File.join(directory, "results.json")))
      bench::Report.write(result, File.join(directory, "README.md"))
    end

    desc "Run one row on the working tree alone and print what it measured."
    task :row, [:id] do |_task, args|
      require_relative "../../benchmark/v2/build"
      require_relative "../../benchmark/v2/driver"
      require_relative "../../benchmark/v2/terminal"

      bench = Kobako::Bench::V2
      result = Kobako::Bench::V2::Lock.hold do
        bench::Driver.new(roots: { "current" => bench::Build.current }, rows: [args.fetch(:id)]).call
      end
      puts bench::Terminal.lines(result)
    end
  end

  desc "Run the attribution tool [name] in benchmark/v2/tools/ on the working tree alone and print what it measured."
  task :tool, [:name] do |_task, args|
    require_relative "../../benchmark/v2/build"
    require_relative "../../benchmark/v2/driver"
    require_relative "../../benchmark/v2/terminal"

    bench = Kobako::Bench::V2
    name = args.fetch(:name)
    tool = bench.tool(name)
    require tool
    result = Kobako::Bench::V2::Lock.hold do
      bench::Driver.new(roots: { "current" => bench::Build.current }, requires: [tool],
                        rows: bench.tool_rows(name)).call
    end
    puts bench::Terminal.lines(result)
  end
end
