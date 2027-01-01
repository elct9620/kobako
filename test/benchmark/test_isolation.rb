# frozen_string_literal: true

require "English"
require "test_helper"

require_relative "../../benchmark/isolation"

# The other ways to isolate a step run the same step and are read the
# same way kobako is: a spawned process finishes its step, and each idle
# unit is read as the memory it holds of its own.
class KobakoBenchIsolationTest < Minitest::Test
  ISOLATION = Kobako::Bench::Isolation

  def test_a_spawned_process_runs_the_step_to_its_end
    reader, writer = IO.pipe
    Process.wait(ISOLATION.spawn_ruby(writer))
    writer.close

    assert_equal "ready", reader.read.strip, "the spawned process must finish the Code Mode step before it exits"
    assert_predicate $CHILD_STATUS, :success?, "the spawned process must exit cleanly after its step"
  ensure
    reader&.close
  end

  def test_idle_forks_and_spawns_are_read_as_the_memory_each_holds
    skip "no per-process footprint on #{RUBY_PLATFORM}" unless Kobako::Bench::Host.footprint

    { forks: ISOLATION.idle_forks, spawns: ISOLATION.idle_spawns }.each do |kind, reading|
      assert_equal %w[footprint], reading.keys, "idle #{kind} must be read as their footprint"
      assert_operator reading["footprint"], :>, 0,
                      "an idle Ruby process must read as memory of its own, not as nothing"
    end
  end
end
