# frozen_string_literal: true

require "test_helper"

# E2E — a guest running in the real Guest Binary that repeats one act past the
# 1,024 spans its trace keeps of each name, then calls a Service.
class TestObservabilityTraceCapacity < Minitest::Test
  include E2eGuestHelper
  include NetworkSandboxes

  # A sampled Sandbox whose egress rules allow db.test alone, with a Service
  # at Host::After and one yielding +n+ times at Host::Many.
  def sandbox
    mock_sandbox(mock_resolving({}), sample_rate: 1.0) { |net| net.endpoint "db.test", port: 5432, protocol: :tcp }
      .bind("Host::After", -> { true })
      .bind("Host::Many", ->(n, &block) { n.times { block.call } })
  end

  # How many spans of each name a run of +flood+ then a Service call keeps,
  # and how many events it dropped.
  def spans_after(flood)
    execution = sandbox.eval([flood, "Host::After.call"].join("\n"))
    entries = execution.events.select { |event| event.phase == :entry }
    [entries.map(&:name).tally, execution.dropped_events]
  end

  # @behavior OB-158
  def test_refused_connects_never_crowd_out_a_later_service_call
    span_counts, dropped_events = spans_after('1030.times { TCPSocket.new("203.0.113.9", 5432) rescue nil }')

    assert_equal [1024, 1], span_counts.values_at("net:connect", "service:call"),
                 "a guest refused 1,030 TCPSocket.new must leave 1,024 net:connect spans, and the service:call it " \
                 "makes afterwards must still be recorded"
    assert_operator dropped_events, :>=, 6,
                    "Execution#dropped_events must count the net:connect spans past the first 1,024"
  end

  # @behavior OB-158
  def test_yields_never_crowd_out_a_later_service_call
    assert_equal [{ "sandbox:invocation" => 1, "sandbox:instantiate" => 1, "sandbox:guest" => 1,
                    "service:call" => 2, "service:yield" => 1024 }, 6],
                 spans_after("Host::Many.call(1030) { 1 }"),
                 "a Service yielding 1,030 times must leave 1,024 service:yield spans and six dropped events, and " \
                 "the service:call the guest makes afterwards must still be recorded"
  end
end
