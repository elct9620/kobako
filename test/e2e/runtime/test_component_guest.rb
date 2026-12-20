# frozen_string_literal: true

require "test_helper"

# A Guest Binary built as a component runs through the same Sandbox as a
# core module. The fixture's dispatch asks for the Preamble, calls the bound
# Service, and answers with what came back.
class TestComponentGuest < Minitest::Test
  include GuestGuard

  FIXTURE_PATH = TestPaths.fixture("component_round_trip.wat")

  # Answers from its block's answer, so the yield crossing back into the
  # component is part of what comes back.
  class Doubler
    def each
      yield * 2
    end
  end

  def setup
    require_fixture(FIXTURE_PATH)
  end

  # @behavior RT-449
  def test_a_component_guest_answers_with_what_the_service_returned
    sandbox = Kobako::Sandbox.new(wasm_path: FIXTURE_PATH)
    sandbox.bind("S", Doubler.new)

    assert_equal 14, sandbox.eval("").value,
                 "a Guest Binary built as a component, calling a Service bound on the Sandbox through " \
                 "Sandbox#eval, must answer with what the Service returned"
  end
end
