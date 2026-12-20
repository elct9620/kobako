# frozen_string_literal: true

require "test_helper"
require "support/keeps_yield_failure"

# A Guest Binary built as a component hands its messages over as lists the
# host lifts, so the 16 MiB message cap is judged on a list's length. One
# fixture answers one byte past it, its dispatch under Sandbox#eval and its
# block under Sandbox#run; another sends an upcall that long. The memory
# limit sits above the cap, so the cap is what refuses each message.
class TestComponentMessagePastCap < Minitest::Test
  include GuestGuard

  FIXTURE_PATH = TestPaths.fixture("component_oversized_answer.wat")
  REQUEST_PATH = TestPaths.fixture("component_oversized_request.wat")
  MEMORY_LIMIT = 64 << 20

  def setup
    require_fixture(FIXTURE_PATH)
    @sandbox = Kobako::Sandbox.new(wasm_path: FIXTURE_PATH, memory_limit: MEMORY_LIMIT)
  end

  # The fixture answers with the Fault its upcall came back with.
  # @behavior WE-060
  def test_an_upcall_past_the_cap_is_answered_with_a_fault
    sandbox = Kobako::Sandbox.new(wasm_path: REQUEST_PATH, memory_limit: MEMORY_LIMIT)

    assert_equal "request payload exceeds the 16 MiB limit", sandbox.eval("").value,
                 "a component sending an upcall one byte past 16 MiB through Sandbox#eval must be answered " \
                 "with a Fault saying the request is past the cap"
  end

  # @behavior WE-060
  def test_a_dispatch_answer_past_the_cap_fails_the_run
    error = assert_raises(Kobako::TrapError) { @sandbox.eval("") }
    assert_match(/result payload exceeds the 16 MiB limit/, error.message,
                 "a component answering its dispatch one byte past 16 MiB through Sandbox#eval must fail " \
                 "the run as past the cap")
  end

  # @behavior WE-060
  def test_a_block_answer_past_the_cap_fails_the_services_yield
    recorder = KeepsYieldFailure.new
    @sandbox.bind("S", recorder)

    @sandbox.run(:Anything)
    assert_match(/block result payload exceeds the 16 MiB limit/, recorder.failure&.message.to_s,
                 "a component answering a yield one byte past 16 MiB through Sandbox#run must fail the " \
                 "Service's yield as past the cap")
  end
end
