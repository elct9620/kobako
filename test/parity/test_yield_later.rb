# frozen_string_literal: true

require "test_helper"

# Differential parity — a block failure its Service lets go only after
# yielding again: Ruby knows it by the identity of what it raised, the SDK by
# what the +YieldError+ carries, and both must hand the guest the raise of
# the same yield.
class TestParityYieldLater < Parity::Case
  # Each exception carries the argument of the yield that raised it, so the
  # guest can say which one it rescued. The blocks raise at every yield, then
  # at the first alone.
  INVOCATIONS = ["", " if x == 1"].map do |condition|
    { verb: "eval",
      source: "begin; MyService::KV.all(1, 2, 3) { |x| raise(ArgumentError, 'bad ' + x.to_s)#{condition}; x }; " \
              "rescue ArgumentError => e; e.class.to_s + ': ' + e.message; end" }
  end.freeze

  # @behavior T-402
  def test_a_block_raise_let_go_after_a_later_yield
    assert_parity Parity::Scenario.new(
      name: "yield-block-raise-after-later-yields",
      services: [{ name: "MyService::KV", methods: { all: { behavior: "yield_all" } } }],
      invocations: INVOCATIONS
    )
  end
end
