# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/segments"

# A sampled run's events and usage fold into the coarse segments.
class KobakoBenchSegmentsTest < Minitest::Test
  SEGMENTS = Kobako::Bench::Segments
  Event = Struct.new(:name, :phase, :id, :parent_id, :time)
  Usage = Struct.new(:wall_time, :cpu_time, :delays)
  Run = Struct.new(:events, :dropped_events, :usage)

  def span(name, id, parent, from, to)
    [Event.new(name, :entry, id, parent, from), Event.new(name, :exit, id, nil, to)]
  end

  def build_run(dropped_events: 0)
    events = [*span("sandbox:invocation", 0, nil, 0.0, 10.0), *span("sandbox:instantiate", 1, 0, 0.0, 1.0),
              *span("sandbox:guest", 2, 0, 1.0, 9.0), *span("service:call", 3, 2, 2.0, 6.0),
              *span("service:yield", 4, 3, 3.0, 5.0), *span("service:call", 5, 4, 3.5, 4.0),
              *span("mount:policy", 6, 2, 7.0, 7.5), Event.new("net:deny_access", :instant, 7, 2, 8.0)]
    delays = { io: { count: 1, total: 0.25 }, lock: { count: 0, total: 0.0 }, gvl: { count: 1, total: 0.5 } }
    Run.new(events, dropped_events, Usage.new(10.0, 6.0, delays))
  end

  def test_a_run_folds_into_its_segments
    assert_equal({ "setup" => 1.0, "guest" => 8.0, "service" => 4.0, "wait" => 0.75, "callback" => 0.5 },
                 SEGMENTS.of(build_run),
                 "a run must fold into setup, guest, top-level Service time, its waits, and its callbacks")
  end

  def test_a_service_call_under_another_is_not_counted_again
    assert_equal 4.0, SEGMENTS.of(build_run)["service"],
                 "a Service call made inside another's yield must not be added to the Service segment"
  end

  def test_a_run_that_dropped_events_keeps_only_its_time_off_the_cpu
    assert_equal({ "wait" => 4.0 }, SEGMENTS.of(build_run(dropped_events: 1)),
                 "a run that dropped events must keep only wall time minus CPU time")
  end
end
