# frozen_string_literal: true

require "test_helper"

# E2E — what a sampled run records of itself through the real Guest Binary:
# its invocation as the root, its instantiation and its guest beneath it, and what a
# failure leaves on the root's exit. A run left out of the sample carries no
# trace at all, which differs from a trace that holds nothing.
class TestObservabilityRecording < Minitest::Test
  include CallbackSpans
  include E2eGuestHelper

  def sampled_sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0)

  def points(execution) = execution.events.map { |event| [event.name, event.phase] }

  # @behavior OB-001
  def test_a_sampled_run_opens_and_closes_its_invocation_as_the_root
    first, *, last = sampled_sandbox.eval("1 + 1").events

    assert_equal ["sandbox:invocation", :entry, nil], first.to_h.values_at(:name, :phase, :parent_id),
                 "a run on a Sandbox with sample_rate: 1.0 must record its first event as the sandbox:invocation " \
                 "entry, with no parent"
    assert_equal ["sandbox:invocation", :exit, first.id], last.to_h.values_at(:name, :phase, :id),
                 "the same run must record its last event as the exit of that sandbox:invocation entry"
  end

  # @behavior OB-002
  def test_a_sampled_run_records_its_instantiation_and_its_guest_under_the_root
    events = sampled_sandbox.eval("1 + 1").events
    root = events.first.id
    parents = events.select { |event| event.phase == :entry }.to_h { |event| [event.name, event.parent_id] }

    assert_equal({ "sandbox:instantiate" => root, "sandbox:guest" => root },
                 parents.slice("sandbox:instantiate", "sandbox:guest"),
                 "a sampled #eval must record sandbox:instantiate and sandbox:guest entries naming the root as parent")
  end

  # @behavior OB-004
  def test_a_run_left_out_of_the_sample_carries_no_trace
    execution = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 0).eval("1 + 1")

    assert_equal [nil, nil, nil], [execution.events, execution.dropped_events, execution.started_at],
                 "a run on a Sandbox with sample_rate: 0 must answer nil for events, dropped_events and started_at"
  end

  # @behavior OB-007
  def test_a_sandbox_sample_rate_outside_zero_to_one_is_refused
    assert_raises(ArgumentError, "Sandbox.new(sample_rate: -0.1) must raise ArgumentError") do
      Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: -0.1)
    end
  end

  # @behavior OB-008
  def test_each_exit_closes_an_entry_recorded_before_it
    open = []
    sampled_sandbox.eval("1 + 1").events.each do |event|
      next open << event.id if event.phase == :entry

      assert_includes open, event.id,
                      "the #{event.name} exit of a sampled #eval must share its id with an earlier entry"
      open.delete(event.id)
    end
  end

  # @behavior OB-009
  def test_event_times_count_from_the_start_and_never_go_back
    times = sampled_sandbox.eval("1 + 1").events.map(&:time)

    assert_operator times.first, :>=, 0.0, "a sampled run's first event time must be at least zero"
    assert_equal times.sort, times, "a sampled run's event times must never go back from one event to the next"
  end

  # @behavior OB-010
  def test_a_runs_events_cannot_be_changed
    events = sampled_sandbox.eval("1 + 1").events

    assert_predicate events, :frozen?, "Execution#events must answer a frozen Array"
    assert events.all? { |event| event.frozen? && event.payload.frozen? },
           "each Event Execution#events answers, and its payload, must be frozen"
  end

  # @behavior OB-011
  def test_a_trapped_run_closes_the_root_with_its_trap
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, timeout: 0.05)
    error = assert_raises(Kobako::TimeoutError) { sandbox.eval("loop {}") }

    assert_equal ["Kobako::TimeoutError", "wall-clock deadline exceeded"],
                 error.execution.events.last.payload.fetch(:exception),
                 "a sampled run past its timeout must close sandbox:invocation with the timeout error's class " \
                 "and the reason the run ended"
  end

  # @behavior OB-012
  def test_a_guest_failure_closes_the_root_with_the_guests_exception
    error = assert_raises(Kobako::SandboxError) { sampled_sandbox.eval('raise "boom"') }

    assert_equal %w[RuntimeError boom], error.execution.events.last.payload.fetch(:exception),
                 "a sampled script raising RuntimeError, 'boom' must close sandbox:invocation with that " \
                 "class and message"
  end

  # @behavior OB-105
  def test_a_guest_failure_closes_the_sandbox_guest_span_with_the_guests_exception
    error = assert_raises(Kobako::SandboxError) { sampled_sandbox.eval('raise "boom"') }

    assert_equal({ exception: %w[RuntimeError boom] }, exit_payload_of(error.execution.events, "sandbox:guest"),
                 "a sampled script raising RuntimeError, 'boom' must close sandbox:guest with that class and " \
                 "message, as it closes sandbox:invocation")
  end

  # @behavior OB-106
  def test_a_trap_closes_the_sandbox_guest_span_as_forced
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, timeout: 0.05)
    error = assert_raises(Kobako::TimeoutError) { sandbox.eval("loop {}") }

    assert_equal({ forced: true }, exit_payload_of(error.execution.events, "sandbox:guest"),
                 "a sampled run past its timeout must close sandbox:guest with forced: true and no exception")
  end

  # @behavior OB-097
  def test_a_failure_message_utf8_cannot_spell_keeps_its_text_in_the_trace
    service = Object.new
    def service.call = raise(ArgumentError, "bad \xFF byte".b)
    sandbox = sampled_sandbox
    sandbox.bind("Host::Binary", service)
    events = sandbox.eval("begin; Host::Binary.call; rescue => e; nil; end").events

    assert_equal ["ArgumentError", "bad \uFFFD byte"], exit_payload_of(events, "service:call")[:exception],
                 "a Service raising ArgumentError with the binary message \"bad \\xFF byte\" must close service:call " \
                 "with that message in UTF-8, the byte UTF-8 cannot spell replaced"
  end

  # Each NaN is a key of its own, so rebuilding the Hash passes the host's
  # bound on comparing its keys.
  # @behavior OB-138
  def test_an_answer_the_host_cannot_read_closes_the_root_with_the_error_it_raises
    error = assert_raises(Kobako::SandboxError) { sampled_sandbox.eval("h = {}; 1000.times { h[Float::NAN] = 1 }; h") }

    assert_equal [error.class.name, error.message], error.execution.events.last.payload.fetch(:exception, nil),
                 "a sampled script answering a Hash of 1,000 NaN keys must close sandbox:invocation with the " \
                 "class and message of the error #eval raises"
  end

  # @behavior OB-096
  def test_an_invocation_the_guest_does_not_serve_closes_the_root_with_the_error_it_raises
    guest = TestPaths.fixture("minimal_unsupported_guest.wat")
    require_fixture(guest)
    error = assert_raises(Kobako::SandboxError) { Kobako::Sandbox.new(wasm_path: guest, sample_rate: 1.0).eval("1") }

    assert_equal [error.class.name, error.message], error.execution.events.last.payload.fetch(:exception),
                 "a sampled #eval a Guest Binary answers as unsupported must close sandbox:invocation with the " \
                 "class and message of the Kobako::SandboxError it raises"
  end
end
