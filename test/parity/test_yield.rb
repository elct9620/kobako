# frozen_string_literal: true

require "test_helper"

# Differential parity — block yield protocol: the synchronous yield
# round-trip, break / next / lambda semantics, nested dispatch frames,
# repeated yields, and the escape hatches must observe identically through
# both frontends.
class TestParityYield < Parity::Case
  YIELD_SERVICE = [
    { name: "MyService::KV",
      methods: { each: { behavior: "yield_each" },
                 answer: { behavior: "value", value: { t: "sym", v: "ok" } } } }
  ].freeze

  # A guest block reaches the Service, each yield round-trips a value,
  # repeated yields run the block once per iteration, and a Service that
  # never yields discards the block silently.
  # @behavior T-103
  def test_yield_round_trip
    assert_parity Parity::Scenario.new(
      name: "yield-round-trip",
      services: YIELD_SERVICE,
      invocations: [
        { verb: "eval", source: "MyService::KV.each(1, 2, 3) { |x| x * 10 }" },
        { verb: "eval", source: "MyService::KV.answer { raise 'never runs' }" }
      ]
    )
  end

  # `break val` terminates the Service with +val+ as the call's value,
  # `next val` / fallthrough feed the yield site, and a lambda block's
  # `break` behaves as a plain return.
  # @behavior T-104
  def test_break_next_semantics
    assert_parity Parity::Scenario.new(
      name: "yield-break-next-lambda",
      services: YIELD_SERVICE,
      invocations: [
        { verb: "eval", source: "MyService::KV.each(1, 2, 3) { |x| break :stop if x == 2; x * 2 }" },
        { verb: "eval", source: "MyService::KV.each(1, 2) { |x| next x + 5 }" },
        { verb: "eval", source: "MyService::KV.each(7, &->(x) { break x * 3 })" }
      ]
    )
  end

  # Nested dispatch frames each hold their own block; an inner break
  # terminates only the inner Service.
  NESTED_SOURCE = <<~RUBY
    Outer::A.each(1, 2) do |a|
      inner = Inner::B.each(10, 20) { |b| b == 20 ? (break :inner_stop) : b + a }
      [a, inner]
    end
  RUBY

  # @behavior T-105
  def test_nested_dispatch
    assert_parity Parity::Scenario.new(
      name: "yield-nested-frames",
      services: [
        { name: "Outer::A", methods: { each: { behavior: "yield_each" } } },
        { name: "Inner::B", methods: { each: { behavior: "yield_each" } } }
      ],
      invocations: [{ verb: "eval", source: NESTED_SOURCE }]
    )
  end

  # A block `return` leaves the method around the Call on both frontends,
  # each unwinding its own Service; an unrepresentable block value
  # surfaces at the Service's yield site and, unrescued, attributes to the
  # service origin.
  ESCAPE_INVOCATIONS = [
    { verb: "eval", source: "def leaker; MyService::KV.each(5) { |x| return x }; end; leaker" },
    { verb: "eval",
      source: "def crosser; MyService::KV.each(5) { |x| return x }; rescue => e; e.class.to_s; end; crosser" },
    { verb: "eval", source: "MyService::KV.each(1) { |_x| Object.new }" },
    { verb: "eval",
      source: "begin; MyService::KV.each(1) { |_x| Object.new }; rescue => e; e.class.to_s; end" }
  ].freeze

  # @behavior T-106
  def test_yield_escapes
    assert_parity Parity::Scenario.new(
      name: "yield-escapes",
      services: YIELD_SERVICE,
      invocations: ESCAPE_INVOCATIONS
    )
  end

  # A block that raises reaches the Service's yield site and, left
  # unrescued there, continues in the guest frame that raised it. Both
  # frontends decide independently which failure came back from a yield —
  # Ruby by the identity of what it raised, the SDK by the +YieldError+
  # variant — so what the guest ends up rescuing, and what the Host App
  # sees when it does not, is where they could diverge.
  BLOCK_RAISE_INVOCATIONS = [
    { verb: "eval", source: "MyService::KV.each(1) { |_x| raise 'from the block' }" },
    { verb: "eval",
      source: "begin; MyService::KV.each(1) { |_x| raise 'from the block' }; " \
              "rescue => e; e.class.to_s + ': ' + e.message; end" }
  ].freeze

  # @behavior T-107
  def test_unrescued_block_raise
    assert_parity Parity::Scenario.new(
      name: "yield-block-raise",
      services: YIELD_SERVICE,
      invocations: BLOCK_RAISE_INVOCATIONS
    )
  end

  # A guest +String+ stops at 1 MiB, so the answer past the message cap is
  # many; room to build them keeps the guest's own memory cap out of the way.
  OVERSIZED_ANSWER = "MyService::KV.each(1) { |_x| Array.new(18) { 'x' * 1_000_000 } }"

  # @behavior T-394
  def test_an_answer_past_the_message_cap
    assert_parity Parity::Scenario.new(
      name: "yield-answer-past-cap",
      options: { memory_limit: 256 << 20 },
      services: YIELD_SERVICE,
      invocations: [
        { verb: "eval", source: OVERSIZED_ANSWER },
        { verb: "eval", source: "begin; #{OVERSIZED_ANSWER}; rescue => e; e.class.to_s + ': ' + e.message; end" }
      ]
    )
  end

  # The guest cannot hand a service this much, so the service makes its own.
  # @behavior T-396
  def test_arguments_past_the_message_cap
    assert_parity Parity::Scenario.new(
      name: "yield-arguments-past-cap",
      services: [{ name: "MyService::Big", methods: { give: { behavior: "yield_sized", size: 17 << 20 } } }],
      invocations: [
        { verb: "eval", source: "MyService::Big.give { |_x| :ran }" },
        { verb: "eval",
          source: "begin; MyService::Big.give { |_x| :ran }; rescue => e; e.class.to_s + ': ' + e.message; end" }
      ]
    )
  end
end
