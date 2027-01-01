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
    guest_error, exception = failure_of("Host::Store.nope")

    assert_equal ["Kobako::NoServiceError", guest_error], [guest_error.first, exception],
                 "a guest calling a method its Service lacks must close the service:call span with " \
                 "Kobako::NoServiceError and the message, as the guest rescues it"
  end

  # @behavior OB-142
  def test_a_call_past_the_value_budget_closes_with_the_class_the_guest_reads
    guest_error, exception = failure_of("a = Array.new(100_000); Host::Store.fetch(a, a, a)")

    assert_equal ["Kobako::Transport::Error", guest_error], [guest_error.first, exception],
                 "a guest passing 300,000 values to a Service must close the service:call span with " \
                 "Kobako::Transport::Error and the message, as the guest rescues it"
  end

  # @behavior OB-144
  def test_an_exception_of_a_class_with_no_name_records_its_nearest_named_class
    nested_class = Module.new.const_set(:Missing, Class.new(KeyError))

    { "an anonymous KeyError" => Class.new(KeyError), "a KeyError under an anonymous module" => nested_class }
      .each do |description, error_class|
      _, exception = failure_of("Host::Store.call", service: -> { raise error_class, "gone" })

      assert_equal %w[KeyError gone], exception,
                   "a Service raising #{description} must close its service:call span with KeyError, the nearest " \
                   "class that has a name"
    end
  end

  # @behavior OB-144
  def test_an_exception_of_a_class_with_no_name_ending_the_run_names_the_root_by_its_nearest_named_class
    executions = []
    subscriber = Object.new
    subscriber.define_singleton_method(:emit) { |execution, *| executions << execution }
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, subscribers: [subscriber])
    sandbox.bind("Host::Stop", -> { raise Class.new(NotImplementedError), "stop" })

    assert_raises(NotImplementedError) { sandbox.eval("Host::Stop.call") }
    assert_equal %w[NotImplementedError stop],
                 exit_payload_of(executions.fetch(0).events, "sandbox:invocation")[:exception],
                 "a Service ending the run with an anonymous NotImplementedError must close the root span " \
                 "with NotImplementedError, the nearest class that has a name"
  end
end
