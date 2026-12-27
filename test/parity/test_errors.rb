# frozen_string_literal: true

require "test_helper"

# Differential parity — error taxonomy: each failure origin must reach
# the same neutral status and guest class through both frontends.
class TestParityErrors < Parity::Case
  # @behavior OC-024
  # Both an anonymous raise and one of the guest's own class are run,
  # since a frontend could carry the class for one and not the other.
  def test_uncaught_guest_exception
    assert_parity Parity::Scenario.new(
      name: "uncaught-raise",
      invocations: [
        { verb: "eval", source: 'raise "boom"' },
        { verb: "eval", source: 'class MyFault < StandardError; end; raise MyFault, "typed"' }
      ]
    )
  end

  # @behavior OC-025
  # A frontend attributing this as a trap would tell its Host App to
  # discard a Sandbox that never ran anything.
  def test_compile_failure
    assert_parity Parity::Scenario.new(
      name: "compile-failure",
      invocations: [{ verb: "eval", source: "def broken(" }]
    )
  end

  # @behavior OC-051
  def test_calls_nested_without_end
    assert_parity Parity::Scenario.new(
      name: "calls-nested-without-end",
      services: [{ name: "Host::Service", methods: { each: { behavior: "yield_each" } } }],
      invocations: [
        { verb: "eval", source: "def nest(level) = Host::Service.each(level) { |n| nest(n + 1) }\nnest(0)" }
      ]
    )
  end

  # @behavior OC-057
  # Both a nonzero and a zero status, since a frontend could read the
  # status from a trap's message and still attribute a success.
  def test_guest_exit
    assert_parity Parity::Scenario.new(
      name: "guest-exit",
      invocations: [
        { verb: "eval", source: "exit!(3)" },
        { verb: "eval", source: "exit!(0)" }
      ]
    )
  end

  # @behavior OC-026
  def test_timeout_cap
    assert_parity Parity::Scenario.new(
      name: "timeout-cap",
      options: { timeout_ms: 300 },
      invocations: [{ verb: "eval", source: "loop { }" }]
    )
  end

  # @behavior OC-027
  def test_memory_limit_cap
    assert_parity Parity::Scenario.new(
      name: "memory-limit-cap",
      options: { memory_limit: 2 << 20, timeout_ms: 5000 },
      invocations: [{ verb: "eval", source: 'a = []; 200.times { a << ("x" * 100_000) }; nil' }]
    )
  end

  # @behavior OC-027
  def test_memory_default_cap
    assert_parity Parity::Scenario.new(
      name: "memory-default-cap",
      invocations: [{ verb: "eval", source: 'a = []; 200.times { a << ("x" * 100_000) }; nil' }]
    )
  end
end
