# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/sessions"

# Sessions waiting together are read only once every one of them waits,
# and every one is answered afterwards.
class KobakoBenchSessionsTest < Minitest::Test
  SESSIONS = Kobako::Bench::Sessions

  def test_every_session_waits_before_it_is_read_and_is_answered_after
    model = Kobako::Bench::Workloads::Model.new
    asked = Queue.new
    answers = Queue.new
    reading = SESSIONS.waiting_cost(model, 5) do
      asked << true
      answers << model.complete("next step")
    end

    assert_equal 5, asked.size, "the reading must wait for every session to ask the model"
    assert_equal %w[done] * 5, Array.new(5) { answers.pop }, "every waiting session must be answered after the reading"
    assert_equal %w[cpu footprint], reading.keys.sort, "a reading must name the memory and the CPU it measured"
  end

  def test_sessions_that_never_reach_the_model_fail_the_reading_instead_of_hanging_it
    model = Kobako::Bench::Workloads::Model.new(arrival: 0.2)

    error = assert_raises(RuntimeError) { SESSIONS.waiting_cost(model, 3) { nil } }
    assert_match(/0 of 3 callers/, error.message, "the failure must say how many sessions arrived of how many")
  end

  def test_more_sessions_than_the_guest_thread_limit_all_wait_at_once_when_carried
    model = Kobako::Bench::Workloads::Model.new(arrival: 10)
    sandbox = SESSIONS.model_sandbox(model)

    reading = with_guest_threads(2) do
      SESSIONS.with_guest_threads(4) do
        SESSIONS.waiting_cost(model, 4) { sandbox.eval('LLM::Model.complete("next step")') }
      end
    end

    assert_equal %w[cpu footprint], reading.keys.sort, "four sessions must all wait on the model past a limit of two"
  end

  def test_idle_sandboxes_are_read_as_the_memory_each_one_adds
    reading = SESSIONS.idle(10)

    assert_equal %w[footprint], reading.keys, "an idle reading must name the memory it measured"
    assert_kind_of Float, reading["footprint"], "the memory must be read per Sandbox, not in total"
  end

  private

  # Run the block under a guest thread limit of +count+, which it must
  # leave as it found, and restore the process's own afterwards.
  def with_guest_threads(count)
    limit = Kobako.max_guest_threads
    Kobako.max_guest_threads = count
    yield.tap { assert_equal count, Kobako.max_guest_threads, "the guest thread limit must be restored" }
  ensure
    Kobako.max_guest_threads = limit
  end
end
