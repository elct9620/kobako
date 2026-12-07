# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/result"

# Whether a session gates at all: only the platform's counter decides, as
# each row carries the load it was measured under and is judged by that.
class KobakoBenchResultTest < Minitest::Test
  RESULT = Kobako::Bench::Result

  def test_a_session_gates_exactly_where_instructions_are_counted
    assert_equal !Kobako::Bench::Counter.instructions.nil?, RESULT.gated?,
                 "a session must gate exactly when the platform counts instructions, whatever its load"
  end
end
