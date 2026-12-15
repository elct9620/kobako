# frozen_string_literal: true

require "test_helper"
require "opentelemetry/sdk"

# E2E — the fields a guest span's OpenTelemetry span keeps: those the guest
# left out, or that name no attribute, are counted on the span.
class TestObservabilityOpenTelemetryGuestFields < Minitest::Test
  include E2eGuestHelper
  include ExportedSpans

  def setup
    @subscriber = Kobako::OpenTelemetry::Subscriber.new(tracer_provider: exporting_provider)
  end

  # @behavior OB-090
  def test_a_guest_span_that_left_fields_out_carries_how_many
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0)
    execution = sandbox.eval(%(Kobako.instrument("parse", a: "y" * 3000, b: "y" * 3000) { 1 }))
    attributes = export_span(execution, "parse")&.attributes

    assert_equal [["a"], 1], [attributes&.keys&.grep_v(/\Akobako\./), attributes&.dig("kobako.dropped_fields")],
                 "a guest's Kobako.instrument(\"parse\") with two 3000-byte text fields must become a span " \
                 "carrying the first field and kobako.dropped_fields 1"
  end

  # @behavior OB-104
  def test_a_guest_field_with_an_empty_key_or_no_value_is_left_out_and_counted
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0)
    execution = sandbox.eval(%(Kobako.instrument("parse", "" => 1, gone: nil, rows: 2) { 1 }))
    attributes = export_span(execution, "parse")&.attributes

    assert_equal({ "rows" => 2, "kobako.dropped_fields" => 2 }, attributes,
                 "a guest's Kobako.instrument(\"parse\") with a field under the empty key, gone: nil, and rows: 2 " \
                 "must become a span carrying rows and kobako.dropped_fields 2")
  end
end
