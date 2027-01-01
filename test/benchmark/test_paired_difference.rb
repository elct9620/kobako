# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/paired_difference"

# A row measured against its minus step reads what the step adds: the two
# are called in turns, so a drift of the process falls on both and leaves
# their difference.
class KobakoBenchPairedDifferenceTest < Minitest::Test
  PAIRED_DIFFERENCE = Kobako::Bench::PairedDifference

  # A reading that drifts by one more on every read, as a process warming
  # or cooling does, beside the cost each step adds.
  class DriftsEachRead
    attr_reader :order

    def initialize
      @value = 0
      @drift = 0
      @order = []
    end

    def read = { "time" => @value += (@drift += 1) }

    def stepper(name, cost) = -> { (@order << name) && (@value += cost) }
  end

  def test_the_step_and_its_minus_run_in_turns_each_first_as_often
    clock = DriftsEachRead.new
    PAIRED_DIFFERENCE.in_turns(4, [clock.stepper(:step, 5), clock.stepper(:minus, 1)], clock.method(:read))

    assert_equal %i[step minus minus step step minus minus step], clock.order,
                 "a step and its minus step must take turns, each going first as often, so both share every drift"
  end

  def test_a_steady_drift_cancels_from_the_difference
    clock = DriftsEachRead.new
    step, minus = PAIRED_DIFFERENCE.in_turns(50, [clock.stepper(:step, 5), clock.stepper(:minus, 1)],
                                             clock.method(:read))

    assert_in_delta 4.0, PAIRED_DIFFERENCE.difference(step, minus, 1)["time"], 1e-12,
                    "what a step adds must be its own cost exactly while the process drifts steadily beside it"
  end

  def test_the_difference_is_per_repeat
    difference = PAIRED_DIFFERENCE.difference({ "time" => 30.0 }, { "time" => 10.0 }, 4)

    assert_in_delta 5.0, difference["time"], 1e-12, "what a step adds must be divided by the times it repeats the part"
  end

  def test_a_count_the_machine_cannot_give_stays_unread
    difference = PAIRED_DIFFERENCE.difference({ "instructions" => nil, "allocations" => 8.0 },
                                              { "instructions" => nil, "allocations" => 2.0 }, 2)

    assert_equal({ "instructions" => nil, "allocations" => 3.0 }, difference,
                 "a count no side could read must stay unread while the others are still reduced")
  end
end
