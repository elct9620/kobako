# frozen_string_literal: true

require "test_helper"

# E2E — a Service answer past the 16 MiB message cap reaches the guest as a
# failure in its place, and its call's span closes with that same failure.
class TestObservabilityServiceAnswerPastCap < Minitest::Test
  include E2eGuestHelper

  # A Service whose answer is past the message cap.
  class AnswersPastTheCap
    def fetch = "x" * ((16 << 20) + 1)
  end

  # @behavior OB-111
  def test_a_service_answer_too_large_for_a_message_closes_its_call_with_that_failure
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0)
    sandbox.bind("Host::Store", AnswersPastTheCap.new)
    execution = sandbox.eval("begin; Host::Store.fetch; rescue => e; e.message; end")

    assert_equal ["Kobako::SandboxError", execution.value], call_exception_of(execution.events),
                 "a Service answering past the 16 MiB message cap must close its service:call span with " \
                 "Kobako::SandboxError and the reason the guest read in place of the answer"
  end

  private

  def call_exception_of(events)
    call = events.find { |event| event.name == "service:call" && event.phase == :entry } or
      flunk("the run recorded no service:call entry: the guest never reached the Service")
    exit = events.find { |event| event.phase == :exit && event.id == call.id } or
      flunk("the service:call span never closed: the run ended inside the Service")
    exit.payload[:exception]
  end
end
