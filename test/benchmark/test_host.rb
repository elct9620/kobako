# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/v2/host"

# What a reporting row's step reads of the process it runs in.
class KobakoBenchV2HostTest < Minitest::Test
  HOST = Kobako::Bench::V2::Host

  def test_memory_the_process_touches_is_resident
    before = HOST.resident_set_size
    refute_nil before, "macOS and Linux, where the benchmark runs, must report the resident set size"
    held = "x" * (64 * 1024 * 1024)

    assert_operator HOST.resident_set_size - before, :>=, 32 * 1024 * 1024,
                    "writing 64 MiB must raise the resident set size by most of it"
    held.clear
  end

  def test_work_spends_cpu_time
    before = HOST.cpu_time
    200_000.times { Object.new }

    assert_operator HOST.cpu_time, :>, before, "running Ruby code must spend process CPU time"
  end
end
