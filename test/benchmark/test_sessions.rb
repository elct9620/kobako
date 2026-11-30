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
    reading = SESSIONS.waiting(model, 5) do
      asked << true
      answers << model.complete("next step")
    end

    assert_equal 5, asked.size, "the reading must wait for every session to ask the model"
    assert_equal %w[done] * 5, Array.new(5) { answers.pop }, "every waiting session must be answered after the reading"
    assert_equal %w[cpu resident], reading.keys.sort, "a reading must name the memory and the CPU it measured"
  end
end
