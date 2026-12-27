# frozen_string_literal: true

require "test_helper"
require "support/sampled_subscribers"

# E2E — a run whose Calls, nested through blocks, use up the host's stack
# rather than the guest's. The Service below runs out of it on its own once
# nested, so no test depends on how deep a stack this machine gives.
class TestE2EYieldNestedOverflow < Minitest::Test
  include E2eGuestHelper

  # Yields until +depth+, then calls itself without end.
  class RecursesOnceNested
    def initialize(depth) = @depth = depth

    def call(level, &block) = level < @depth ? block.call(level + 1) : recurse

    private

    def recurse = recurse
  end

  NESTING = "def nest(level) = Host::Service.call(level) { |deeper| nest(deeper) }\nnest(0)"

  # @behavior T-469
  def test_nested_yields_past_the_hosts_stack_end_as_a_trap
    records = SampledSubscribers::KeepsRecords.new

    error = assert_raises(Kobako::TrapError, "nested yields past the host's stack must raise a TrapError") do
      sandbox_nesting(3, subscribers: [records], sample_rate: 1.0).eval(NESTING)
    end

    assert_instance_of SystemStackError, error.cause, "the TrapError must carry what the Service raised as its cause"
    assert_kind_of Kobako::Execution, error.execution, "the TrapError must carry the run's Execution"
    assert_equal [[error.execution, error]], records.emits, "a subscriber must be handed that failed run once"
  end

  # @behavior T-470
  def test_a_services_own_recursion_raises_as_it_is
    assert_raises(SystemStackError, "a Service recursing with no block open must raise its own SystemStackError") do
      sandbox_nesting(0).eval(NESTING)
    end
  end

  private

  def sandbox_nesting(depth, **)
    Kobako::Sandbox.new(wasm_path: REAL_WASM, **).bind("Host::Service", RecursesOnceNested.new(depth))
  end
end
