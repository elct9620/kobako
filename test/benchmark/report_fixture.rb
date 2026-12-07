# frozen_string_literal: true

require_relative "../../benchmark/rows/headline"
require_relative "../../benchmark/rows/micro"
require_relative "../../benchmark/rows/features"

# Results the benchmark pages' tests render: a session's shape with as
# few rows as each test needs.
module BenchReportFixture
  STEP = "Code Mode step, four tool calls"
  FINGERPRINT = { "cpu" => "Test CPU", "cores" => 8, "os" => "TestOS 1", "ruby" => "ruby 3.4 (test)",
                  "load" => [1.0, 1.5] }.freeze
  BUILD = { "version" => "0.33.0", "revision" => "0123456789abcdef", "wasmtime" => "51.0.0" }.freeze

  def side(time) = { "time" => time, "instructions" => 1.0, "allocations" => 1.0, "spread" => 0.01 }

  def result(rows, previous: nil)
    { "fingerprint" => FINGERPRINT, "method" => { "starts" => 10, "run_duration" => 1.0 },
      "versions" => { "previous" => previous, "current" => BUILD },
      "gated" => true, "rows" => rows }
  end

  # The Code Mode step, its percentiles, and the segments of its recorded
  # runs.
  def code_mode_step(previous: nil)
    current = side(0.0004).merge("p50" => 0.00039, "p99" => 0.0009,
                                 "segments" => { "setup" => 0.00003, "guest" => 0.00035, "service" => 0.00006,
                                                 "wait" => 0.00001 })
    { "id" => "headline/h1-code-mode-step", "previous" => previous, "current" => current,
      "references" => { "CRuby" => 0.0001, "fork" => 0.0016, "spawn" => 0.12 }, "gate" => previous ? "pass" : "new" }
  end

  # +row+ with kobako's value read at each of +times+ across worker starts.
  def spread_over(row, times)
    row.merge("current" => row["current"].merge("samples" => times.map { |time| { "time" => time } }))
  end

  # The loop script, in kobako and in CRuby.
  def vm_loop
    { "id" => "micro/vm-loop", "previous" => nil, "current" => side(0.004), "references" => { "CRuby" => 0.001 },
      "gate" => "new" }
  end

  # A 64 B argument, measured in this release and the one before it.
  def argument(previous)
    { "id" => "micro/argument-64b", "previous" => side(previous), "current" => side(0.00002), "references" => {},
      "gate" => "pass" }
  end

  def reported(name, value) = { "quantities" => { name => value }, "spread" => 0.1 }

  def runaway_loop
    { "id" => "headline/h4-runaway-loop", "previous" => reported("overshoot", 0.009),
      "current" => reported("overshoot", 0.011), "references" => { "kill" => { "overshoot" => 0.001 } },
      "gate" => "ungated" }
  end

  def waiting
    { "id" => "headline/h3-waiting-10", "previous" => nil, "gate" => "new",
      "current" => { "quantities" => { "footprint" => 4096.0, "cpu" => 0.002 }, "spread" => 0.1 },
      "references" => { "fork" => { "footprint" => 1024.0, "cpu" => 0.0001 } } }
  end

  # The line for +label+ in the part of +page+ headed +heading+.
  def line(page, heading, label)
    part(page, heading)&.lines&.find { |text| text.start_with?("| #{label} |") }
  end

  def part(page, heading) = page.split(/^## /).find { |text| text.start_with?(heading) }
end
