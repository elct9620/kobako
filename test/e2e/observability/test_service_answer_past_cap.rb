# frozen_string_literal: true

require "test_helper"

# E2E — an answer past the 16 MiB message cap, a service's or a block's, is
# met as a failure in its place, and its span closes with that same failure.
class TestObservabilityServiceAnswerPastCap < Minitest::Test
  include E2eGuestHelper

  # A service whose answer is past the message cap.
  class AnswersPastTheCap
    def fetch = "x" * ((16 << 20) + 1)
  end

  # @behavior OB-111
  def test_a_service_answer_too_large_for_a_message_closes_its_call_with_that_failure
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0)
    sandbox.bind("Host::Store", AnswersPastTheCap.new)
    execution = sandbox.eval("begin; Host::Store.fetch; rescue => e; e.message; end")

    assert_equal ["Kobako::SandboxError", execution.value],
                 exit_payload_of(execution.events, "service:call")[:exception],
                 "a service answering past the 16 MiB message cap must close its service:call span with " \
                 "Kobako::SandboxError and the reason the guest read in place of the answer"
  end

  # A service that yields once to the guest's block and rescues what its
  # yield raises.
  class YieldsOnce
    def each
      yield
    rescue Kobako::TrapError
      nil
    end
  end

  %i[hold release].each do |gvl|
    # @behavior OB-113
    define_method(:"test_a_block_answer_too_large_for_a_message_closes_its_yield_with_that_failure_under_#{gvl}") do
      # A guest String stops at 1 MiB, so the answer is many; room to build
      # them keeps the guest's own memory cap out of the way.
      sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, gvl: gvl, memory_limit: 256 << 20)
      sandbox.bind("Host::Each", YieldsOnce.new)
      execution = sandbox.eval("Host::Each.each { Array.new(18) { 'x' * 1_000_000 } }")

      assert_equal ["Kobako::SandboxError", "block result payload exceeds the 16 MiB limit"],
                   exit_payload_of(execution.events, "service:yield")[:exception],
                   "a guest block answering past the 16 MiB message cap must close its service:yield span " \
                   "with Kobako::SandboxError and why the answer could not be read, under gvl: #{gvl}"
    end
  end

  private

  def exit_payload_of(events, name)
    entry = events.find { |event| event.name == name && event.phase == :entry } or
      flunk("the run recorded no #{name} entry: that part never started")
    exit = events.find { |event| event.phase == :exit && event.id == entry.id } or
      flunk("the #{name} span never closed: the run ended inside it")
    exit.payload
  end
end
