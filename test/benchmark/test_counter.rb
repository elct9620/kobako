# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/v2/counter"

# The counts the gate compares, read from the running process.
class KobakoBenchV2CounterTest < Minitest::Test
  COUNTER = Kobako::Bench::V2::Counter

  # A machine with hardware counters counts what the work retires; one
  # without, as Linux or a virtual Mac, gives no count either time.
  def test_an_instruction_count_rises_with_the_work_or_is_never_given
    before = COUNTER.instructions
    10_000.times { Object.new }
    after = COUNTER.instructions

    if before.nil?
      assert_nil after, "a machine that gave no instruction count must give none after the work either"
    else
      assert_operator after, :>, before, "running Ruby code must retire counted instructions"
    end
  end

  def test_a_count_is_never_zero
    refute_equal 0, COUNTER.instructions,
                 "a machine whose counters read zero must give no count, or the gate would pass every row"
  end

  def test_only_macos_gives_an_instruction_count
    assert RUBY_PLATFORM.include?("darwin") || COUNTER.instructions.nil?,
           "a platform other than macOS has no counter to read, so it must report none and leave the session ungated"
  end

  def test_allocations_count_the_objects_ruby_allocates
    before = COUNTER.allocations
    Array.new(100) { Object.new }

    assert_operator COUNTER.allocations - before, :>=, 100, "allocating 100 objects must raise the count by 100"
  end
end
