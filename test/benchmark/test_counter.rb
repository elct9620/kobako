# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/v2/counter"

# The counts the gate compares, read from the running process.
class KobakoBenchV2CounterTest < Minitest::Test
  COUNTER = Kobako::Bench::V2::Counter

  def test_a_machine_with_counters_counts_the_instructions_the_process_retires
    before = COUNTER.instructions
    skip "this machine gives no instruction count, as a VM without hardware counters" if before.nil?

    10_000.times { Object.new }

    assert_operator COUNTER.instructions, :>, before, "running Ruby code must retire counted instructions"
  end

  def test_a_count_is_never_zero
    refute_equal 0, COUNTER.instructions,
                 "a machine whose counters read zero must give no count, or the gate would pass every row"
  end

  def test_other_platforms_give_no_instruction_count
    skip "macOS gives an instruction count" if RUBY_PLATFORM.include?("darwin")

    assert_nil COUNTER.instructions, "a platform without a counter must report none so the session is not gated"
  end

  def test_allocations_count_the_objects_ruby_allocates
    before = COUNTER.allocations
    Array.new(100) { Object.new }

    assert_operator COUNTER.allocations - before, :>=, 100, "allocating 100 objects must raise the count by 100"
  end
end
