# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/workloads"

# The shared work holds a row's time against a fair reference: the guest
# and CRuby run the same script to the same answer.
class KobakoBenchWorkloadsTest < Minitest::Test
  include GuestGuard

  WORKLOADS = Kobako::Bench::Workloads

  def setup
    require_guest_binary(File.expand_path("../../data/kobako.wasm", __dir__), build: "rake wasm:build")
  end

  def test_a_code_mode_step_answers_in_the_sandbox_what_cruby_answers
    execution = WORKLOADS.code_mode_step(WORKLOADS.code_mode_sandbox(0))

    assert_equal WORKLOADS.code_mode_in_cruby, execution.value,
                 "the Code Mode step must answer the same Hash in the sandbox as in CRuby, or its reference is unfair"
  end

  def test_the_string_script_answers_in_the_sandbox_what_cruby_answers
    assert_equal WORKLOADS.in_cruby(WORKLOADS::STRINGS, {}), Kobako::Sandbox.new.eval(WORKLOADS::STRINGS).value,
                 "the string script must answer the same in the sandbox as in CRuby, or its reference is unfair"
  end

  def test_the_records_script_answers_in_the_sandbox_what_cruby_answers
    assert_equal WORKLOADS.in_cruby(WORKLOADS::RECORDS, {}), Kobako::Sandbox.new.eval(WORKLOADS::RECORDS).value,
                 "the records script must answer the same Hash in the sandbox as in CRuby, or its reference is unfair"
  end

  def test_a_user_the_lookup_tool_answers_is_held_by_the_guest_as_a_handle
    sandbox = Kobako::Sandbox.new.bind("Repo::Users", WORKLOADS::Users.new)

    value = sandbox.eval('user = Repo::Users.find("ada"); [user.class.to_s, user.name]').value

    assert_equal ["Kobako::Handle", "ada"], value,
                 "a User the tool answers must reach the guest as a Handle it can call through"
  end

  def test_the_store_hands_its_keys_to_a_guest_block
    store = WORKLOADS::KvStore.new
    3.times { |i| store.set("k#{i}", i) }
    execution = WORKLOADS.code_mode_sandbox(0, store: store)
                         .eval("keys = []; KV::Store.each_key(2) { |key| keys << key }; keys")

    assert_equal %w[k0 k1], execution.value, "the store must yield its first keys into the guest's block, one by one"
  end

  def test_a_code_mode_step_calls_its_tools_four_times
    execution = WORKLOADS.code_mode_step(WORKLOADS.code_mode_sandbox(1))
    calls = execution.events.count { |event| event.name == "service:call" && event.phase == :entry }

    assert_equal 4, calls, "a Code Mode step must make the four tool calls an agent's step makes"
  end
end
