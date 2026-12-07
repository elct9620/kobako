# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/load"

# A row's sample is kept apart from other work: the worker waits for the
# load to fall, takes a loaded sample again, and marks the last one loaded.
class KobakoBenchLoadTest < Minitest::Test
  LOAD = Kobako::Bench::Load
  BUSY = Etc.nprocessors * (LOAD::LIMIT + 0.1)
  QUIET = 0.0

  # Loads read in turn, the last repeated once they run out.
  def reader(*loads) = -> { loads.size > 1 ? loads.shift : loads.first }

  def test_a_sample_taken_while_the_machine_was_busy_is_taken_again
    takes = 0
    sample = LOAD.steady(read: reader(QUIET, BUSY, QUIET), pause: ->(_) {}) { { "take" => takes += 1 } }

    assert_equal 2, sample["take"], "a sample whose load passed the limit must be taken again"
    refute sample["loaded"], "a sample taken again while quiet must not be marked loaded"
    assert_equal [QUIET, QUIET], sample["load"], "a sample must record the load at its start and its end"
  end

  def test_a_sample_still_loaded_after_every_attempt_is_kept_and_marked
    sample = LOAD.steady(attempts: 2, read: reader(BUSY), pause: ->(_) {}) { {} }

    assert sample["loaded"], "a sample loaded on its last attempt must be marked loaded"
  end

  def test_a_row_waits_for_the_load_to_fall_before_it_starts
    pauses = []
    LOAD.steady(read: reader(BUSY, BUSY, QUIET), pause: ->(seconds) { pauses << seconds }) { {} }

    assert_equal [LOAD::POLL, LOAD::POLL], pauses, "a row must wait while the load is above the limit"
  end
end
