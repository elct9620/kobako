# frozen_string_literal: true

require "test_helper"
require "etc"

require_relative "../../benchmark/v2/result"

# Whether a session gates at all, from its load and the platform's counter.
class KobakoBenchV2ResultTest < Minitest::Test
  RESULT = Kobako::Bench::V2::Result

  def quiet = [0.0, 0.0]

  def test_a_quiet_session_gates_only_where_instructions_are_counted
    assert_equal !Kobako::Bench::V2::Counter.instructions.nil?, RESULT.gated?(quiet),
                 "a quiet session must gate exactly when the platform counts instructions"
  end

  def test_a_session_whose_load_rose_does_not_gate
    busy = Etc.nprocessors * (RESULT::LOAD_LIMIT + 0.1)

    refute RESULT.gated?([0.0, busy]), "a session whose load ended past the limit per core must not gate"
  end

  def test_a_session_whose_load_was_unread_does_not_gate
    refute RESULT.gated?([nil, 0.0]), "a session whose load could not be read must not gate"
  end
end
