# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/v2/workloads"

# The shared work holds a row's time against a fair reference: the guest
# and CRuby run the same script to the same answer.
class KobakoBenchV2WorkloadsTest < Minitest::Test
  include GuestGuard

  WORKLOADS = Kobako::Bench::V2::Workloads

  def setup
    require_guest_binary(File.expand_path("../../data/kobako.wasm", __dir__), build: "rake wasm:build")
  end

  def test_a_code_mode_step_answers_in_the_sandbox_what_cruby_answers
    execution = WORKLOADS.code_mode_step(WORKLOADS.code_mode_sandbox(0))

    assert_equal WORKLOADS.code_mode_in_cruby, execution.value,
                 "the Code Mode step must answer the same Hash in the sandbox as in CRuby, or its reference is unfair"
  end

  def test_a_code_mode_step_calls_its_tools_four_times
    execution = WORKLOADS.code_mode_step(WORKLOADS.code_mode_sandbox(1))
    calls = execution.events.count { |event| event.name == "service:call" && event.phase == :entry }

    assert_equal 4, calls, "a Code Mode step must make the four tool calls an agent's step makes"
  end
end
