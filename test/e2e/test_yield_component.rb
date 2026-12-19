# frozen_string_literal: true

require "test_helper"
require "support/keeps_yield_failure"

# A Service yielding to a block re-enters a Guest Binary built as a
# component while the component's own call to the Service is under way. The
# fixture's block answers 7 under Sandbox#eval and traps under Sandbox#run.
class TestYieldComponent < Minitest::Test
  include GuestGuard

  FIXTURE_PATH = TestPaths.fixture("component_round_trip.wat")

  # Answers one past what its block answered.
  class Successor
    def each
      yield + 1
    end
  end

  def setup
    require_fixture(FIXTURE_PATH)
    @sandbox = Kobako::Sandbox.new(wasm_path: FIXTURE_PATH)
  end

  # @behavior T-085
  def test_a_yield_into_a_component_answers_with_what_its_block_said
    @sandbox.bind("S", Successor.new)

    assert_equal 8, @sandbox.eval("").value,
                 "a Service yielding through Sandbox#eval into a component whose block answers 7 must get 7 back"
  end

  # @behavior T-165
  def test_a_component_that_traps_inside_its_block_aborts_the_yield
    recorder = KeepsYieldFailure.new
    @sandbox.bind("S", recorder)

    assert_raises(Kobako::TrapError) { @sandbox.run(:Anything) }
    assert_match(/unreachable/, recorder.failure&.message.to_s,
                 "a component trapping inside its block through Sandbox#run must fail the Service's yield " \
                 "with the guest's own trap")
  end
end
