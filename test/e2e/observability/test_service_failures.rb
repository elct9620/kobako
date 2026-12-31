# frozen_string_literal: true

require "test_helper"

# E2E — how a Service call that fails closes its span in a sampled run,
# through the real Guest Binary: with the Service's own exception, or, for a
# call kobako refused, with the class the guest reads.
class TestObservabilityServiceFailures < Minitest::Test
  include CallbackSpans
  include E2eGuestHelper

  class Fetches
    def fetch(key) = { "a" => 1 }.fetch(key)
  end

  # What the guest rescued from +call+, and the exception its service:call
  # span closed with.
  def failure_of(call, service: Fetches.new)
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0).bind("Host::Store", service)
    script = format("begin; %<call>s; rescue => e; [e.class.to_s, e.message]; end", call:)
    execution = sandbox.eval(script)

    [execution.value, exit_payload_of(execution.events, "service:call")[:exception]]
  end

  # @behavior OB-036
  def test_a_service_that_raises_closes_its_call_with_the_exception
    _, exception = failure_of('Host::Store.fetch("missing")')

    assert_equal "KeyError", exception&.first,
                 "a Service raising KeyError must close its service:call span with KeyError as the exception"
    assert_includes exception.last, "missing",
                    "the exception on that exit must carry the Service's own message, naming the missing key"
  end

  # @behavior OB-142
  def test_a_call_to_a_method_the_service_lacks_closes_with_the_class_the_guest_reads
    rescued, exception = failure_of("Host::Store.nope")

    assert_equal ["Kobako::NoServiceError", rescued], [rescued.first, exception],
                 "a guest calling a method its Service lacks must close the service:call span with " \
                 "Kobako::NoServiceError and the message, as the guest rescues it"
  end

  # @behavior OB-142
  def test_a_call_past_the_value_budget_closes_with_the_class_the_guest_reads
    rescued, exception = failure_of("a = Array.new(100_000); Host::Store.fetch(a, a, a)")

    assert_equal ["Kobako::Transport::Error", rescued], [rescued.first, exception],
                 "a guest passing 300,000 values to a Service must close the service:call span with " \
                 "Kobako::Transport::Error and the message, as the guest rescues it"
  end
end
