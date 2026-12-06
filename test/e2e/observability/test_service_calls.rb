# frozen_string_literal: true

require "test_helper"

# E2E — a Service call a sampled run makes, recorded through the real Guest
# Binary as a span under the guest, with each yield back to the guest's block
# beneath it. A Service's failure closes its span with the exception the host
# saw, which the guest never reads.
class TestObservabilityServiceCalls < Minitest::Test
  include E2eGuestHelper

  # A Service answering, raising, and yielding as the scenarios ask.
  class FetchesAndYields
    def fetch(key) = { "a" => 1 }.fetch(key)

    def each_pair
      yield "a", 1
      yield "b", 2
    end
  end

  # A hand-written guest that answers every yield as unsupported, and the
  # Service it calls, which yields once and lets the failure go.
  UNSUPPORTED_GUEST = TestPaths.fixture("minimal_unsupported_guest.wat")

  class YieldsOnce
    def each
      yield
    rescue Kobako::UnsupportedError
      nil
    end
  end

  # A Service that rescues its yield's failure and goes on.
  class GoesOn
    def call
      yield
    rescue Kobako::TrapError
      :went_on
    end
  end

  class FailsOnItsOwn
    def call
      begin
        yield
      rescue Kobako::TrapError
        nil
      end
      raise ArgumentError, "own failure"
    end
  end

  def events_of(script)
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0)
    sandbox.bind("Host::Store", FetchesAndYields.new)
    sandbox.eval(script).events
  end

  def yield_exit_payload_of(events)
    yielded = entry(events, "service:yield") or flunk("the run recorded no service:yield entry: the Service never " \
                                                      "yielded to the guest's block, or the yield went unrecorded")
    exit_of(events, yielded)&.payload
  end

  def entry(events, name) = events.find { |event| event.name == name && event.phase == :entry }

  def exit_of(events, entry) = events.find { |event| event.phase == :exit && event.id == entry.id }

  def exception_of(events, name) = exit_of(events, entry(events, name))&.payload&.dig(:exception)

  # @behavior OB-035
  def test_a_service_call_is_recorded_under_the_guest
    events = events_of('Host::Store.fetch("a")')
    call = entry(events, "service:call")

    assert_equal [entry(events, "sandbox:guest").id, { target: "Host::Store", method: "fetch" }],
                 [call&.parent_id, call&.payload],
                 "a guest calling Host::Store.fetch on a sampled Sandbox must record a service:call entry under " \
                 "sandbox:guest carrying the target and the method"
  end

  # @behavior OB-036
  def test_a_service_that_raises_closes_its_call_with_the_exception
    events = events_of('begin; Host::Store.fetch("missing"); rescue => e; e.message; end')
    exception = exit_of(events, entry(events, "service:call")).payload[:exception]

    assert_equal "KeyError", exception&.first,
                 "a Service raising KeyError must close its service:call span with KeyError as the exception"
    assert_includes exception.last, "missing",
                    "the exception on that exit must carry the Service's own message, naming the missing key"
  end

  # @behavior OB-037
  def test_a_block_breaking_out_of_a_service_call_closes_the_call_as_a_success
    events = events_of("Host::Store.each_pair { |k, _| break k }")

    assert_equal({}, exit_of(events, entry(events, "service:call")).payload,
                 "a guest block breaking out of Host::Store.each_pair must close the service:call span with " \
                 "no exception")
  end

  # @behavior OB-038
  def test_a_service_yielding_to_a_block_records_the_yield_under_its_call
    events = events_of("Host::Store.each_pair { |k, v| v }")
    call = entry(events, "service:call")
    yields = events.select { |event| event.name == "service:yield" && event.phase == :entry }

    assert_equal [call.id, call.id], yields.map(&:parent_id),
                 "a Service yielding twice to the guest's block must record two service:yield entries under " \
                 "its service:call"
  end

  # @behavior OB-087
  def test_a_guest_block_that_raises_closes_its_yield_with_the_exception
    events = events_of('begin; Host::Store.each_pair { raise ArgumentError, "bad pair" }; rescue; nil; end')

    assert_equal({ exception: ["ArgumentError", "bad pair"] }, yield_exit_payload_of(events),
                 "a guest block raising ArgumentError, \"bad pair\" inside Host::Store.each_pair must close its " \
                 "service:yield span with that exception")
  end

  # @behavior OB-088
  def test_a_guest_block_the_run_ends_closes_its_yield_as_forced
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, timeout: 0.1)
    sandbox.bind("Host::Store", FetchesAndYields.new)
    error = assert_raises(Kobako::TimeoutError) { sandbox.eval("Host::Store.each_pair { loop {} }") }

    assert_equal({ forced: true }, yield_exit_payload_of(error.execution.events),
                 "a guest block looping inside Host::Store.each_pair until timeout: 0.1 must close its " \
                 "service:yield span as forced")
  end

  # @behavior OB-093
  def test_a_yield_the_guest_does_not_serve_closes_its_yield_with_the_failure
    require_fixture(UNSUPPORTED_GUEST)
    sandbox = Kobako::Sandbox.new(wasm_path: UNSUPPORTED_GUEST, sample_rate: 1.0)
    sandbox.bind("S", YieldsOnce.new)

    assert_equal({ exception: %w[YieldError Unsupported] }, yield_exit_payload_of(sandbox.run(:Anything).events),
                 "a yield a Guest Binary answers as unsupported through a sampled Sandbox#run must close its " \
                 "service:yield span with YieldError and Unsupported as the exception")
  end

  # @behavior OB-092
  def test_a_guest_block_a_trap_ends_closes_the_yielding_call_with_what_ended_it
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, timeout: 0.1)
    sandbox.bind("Host::Store", FetchesAndYields.new)
    events = assert_raises(Kobako::TimeoutError) { sandbox.eval("Host::Store.each_pair { loop {} }") }.execution.events
    root = exception_of(events, "sandbox:invocation")

    assert_equal ["Kobako::TimeoutError", root], [root&.first, exception_of(events, "service:call")],
                 "a guest block looping inside Host::Store.each_pair until timeout: 0.1 must close the " \
                 "service:call span with Kobako::TimeoutError, the exception the sandbox:invocation root carries"
  end

  # @behavior OB-094
  def test_a_service_that_rescues_its_blocks_trap_closes_its_call_as_it_returned
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, timeout: 0.1)
    sandbox.bind("Host::GoesOn", GoesOn.new)
    events = assert_raises(Kobako::TimeoutError) { sandbox.eval("Host::GoesOn.call { loop {} }") }.execution.events

    assert_equal [{}, "Kobako::TimeoutError"],
                 [exit_of(events, entry(events, "service:call"))&.payload,
                  exception_of(events, "sandbox:invocation")&.first],
                 "a Service rescuing Kobako::TrapError around a guest block looping until timeout: 0.1 must close " \
                 "its service:call span with no exception, while the sandbox:invocation root carries " \
                 "Kobako::TimeoutError"
  end

  # @behavior OB-095
  def test_a_service_that_rescues_its_blocks_trap_and_fails_on_its_own_closes_its_call_with_its_own_failure
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, timeout: 0.1)
    sandbox.bind("Host::Fails", FailsOnItsOwn.new)
    events = assert_raises(Kobako::TimeoutError) { sandbox.eval("Host::Fails.call { loop {} }") }.execution.events

    assert_equal ["ArgumentError", "own failure"], exception_of(events, "service:call"),
                 "a Service rescuing Kobako::TrapError around a guest block looping until timeout: 0.1 and then " \
                 "raising ArgumentError, 'own failure' must close its service:call span with that ArgumentError, " \
                 "not the timeout"
  end
end
