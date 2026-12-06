# frozen_string_literal: true

require "test_helper"

# E2E — what a subscriber's own failure does to the run it was handed and
# to the subscribers after it, through the real Guest Binary.
class TestObservabilitySubscriberFailures < Minitest::Test
  include E2eGuestHelper

  # A subscriber that keeps every record handed to it.
  class KeepsRecords
    attr_reader :emits

    def initialize = @emits = []

    def emit(execution, error) = @emits << [execution, error]
  end

  # A subscriber that raises on every record handed to it.
  class RaisesOnEmit
    def emit(*) = raise(ArgumentError, "subscriber failed")
  end

  def sandbox(*subscribers, **) = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, subscribers:, **)

  # @behavior OB-018
  def test_a_subscriber_that_raises_leaves_the_others_to_run
    keeper = KeepsRecords.new
    error = assert_raises(ArgumentError) { sandbox(RaisesOnEmit.new, keeper).eval("1") }

    assert_equal "subscriber failed", error.message,
                 "a run after which a subscriber raised must raise that subscriber's error to the caller"
    assert_equal 1, keeper.emits.size, "the subscriber after one that raised must still be called"
  end

  # @behavior OB-084
  def test_a_subscriber_failing_after_another_has_failed_is_warned_of
    second = Object.new
    def second.emit(*) = raise(TypeError, "second failed")

    failing_twice = sandbox(RaisesOnEmit.new, second, KeepsRecords.new)
    error = nil
    _, warned = capture_io { error = assert_raises(ArgumentError) { failing_twice.eval("1") } }

    assert_equal ["subscriber failed", true], [error.message, warned.include?("TypeError: second failed")],
                 "a run whose first two subscribers raise must raise the first one's error and warn of the " \
                 "second one's TypeError, got the warning #{warned.inspect}"
  end

  # @behavior OB-077
  def test_a_subscriber_failing_after_a_failed_run_is_that_runs_errors_cause
    error = assert_raises(Kobako::SandboxError) { sandbox(RaisesOnEmit.new).eval('raise "boom"') }

    assert_equal ["boom", ArgumentError, "subscriber failed"],
                 [error.message, error.cause.class, error.cause&.message],
                 "a script that raised, on a Sandbox whose subscriber raises ArgumentError, must raise the " \
                 "script's SandboxError with the subscriber's ArgumentError as its cause"
  end

  # @behavior OB-077
  def test_a_subscriber_raising_with_the_runs_error_as_its_cause_leaves_that_error_raised
    wrapper = Object.new
    def wrapper.emit(_execution, error) = raise(ArgumentError, "wrapped", cause: error)

    error = assert_raises(Kobako::SandboxError) { sandbox(wrapper).eval('raise "boom"') }

    assert_equal "boom", error.message,
                 "a script that raised, on a Sandbox whose subscriber raises an error naming the script's " \
                 "error as its cause, must still raise the script's SandboxError"
  end

  # @behavior OB-078
  def test_a_subscriber_raising_an_interrupt_ends_the_run_at_once
    interrupter = Object.new
    def interrupter.emit(*) = raise(Interrupt, "stop")
    keeper = KeepsRecords.new

    assert_raises(Interrupt, "#eval must raise the Interrupt a subscriber raised") do
      sandbox(interrupter, keeper).eval("1")
    end
    assert_empty keeper.emits, "the subscriber after one that raised Interrupt must not be called"
  end

  # @behavior OB-079
  def test_an_object_answering_no_emit_is_refused_as_a_subscriber
    process = assert_raises(ArgumentError) { Kobako.subscribe(Object.new) }
    own = assert_raises(ArgumentError) { sandbox(Object.new) }

    assert_equal ["a subscriber must answer emit, got Object"] * 2, [process.message, own.message],
                 "Kobako.subscribe and Sandbox.new(subscribers:) must each raise ArgumentError for an Object " \
                 "that answers no emit"
  end
end
