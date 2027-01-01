# frozen_string_literal: true

require "test_helper"
require "opentelemetry/sdk"

# E2E — how the OpenTelemetry subscriber shows a run that records content:
# what went in and came out as each span's input.value and output.value,
# the names trace viewers read off any span.
class TestObservabilityOpenTelemetryContent < Minitest::Test
  include E2eGuestHelper
  include ExportedSpans

  def setup
    @subscriber = Kobako::OpenTelemetry::Subscriber.new(tracer_provider: exporting_provider)
  end

  def recording
    Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, trace_content: true)
                   .bind("Host::Audit", ->(*) { 1 })
  end

  def attributes_of(span, *keys) = span&.attributes&.slice(*keys)

  # @behavior OB-129
  def test_a_recorded_service_call_shows_its_arguments_and_answer
    span = export_span(recording.eval('Host::Audit.call("a")'), "Host::Audit/call")
    expected = { "rpc.system.name" => "kobako", "rpc.method" => "Host::Audit/call",
                 "input.value" => '[["a"],{}]', "input.mime_type" => "application/json",
                 "output.value" => "1", "output.mime_type" => "application/json" }

    assert_equal expected, span&.attributes,
                 'a guest\'s Host::Audit.call("a") answered 1 on a sandbox with trace_content: true must show ' \
                 '[["a"],{}] as its input.value and 1 as its output.value, both application/json, and nothing else'
  end

  # @behavior OB-130
  def test_a_recorded_evaluation_shows_its_source_and_answer_on_the_root
    script = 'print "hi"; 3'
    span = export_span(recording.eval(script), "sandbox:invocation")
    expected = { "input.value" => script, "input.mime_type" => "text/plain",
                 "output.value" => "3", "output.mime_type" => "application/json", "kobako.stdout" => "hi" }

    assert_equal expected, attributes_of(span, *expected.keys),
                 "an #eval printing hi and answering 3 with trace_content: true must show its script as the " \
                 "root's input.value, 3 as its output.value, and hi as kobako.stdout"
  end

  # @behavior OB-131
  def test_a_recorded_process_shows_its_argv_and_what_it_printed
    waiter = recording.open("-e", "print 1", in: :null, out: :capture, err: :capture).last
    assert waiter.join(Handshake::MAX_WAIT), "the process never ended within #{Handshake::MAX_WAIT} s"
    span = export_span(waiter.value.execution, "sandbox:invocation")
    expected = { "input.value" => '["-e","print 1"]', "input.mime_type" => "application/json",
                 "output.value" => "1", "output.mime_type" => "text/plain" }

    assert_equal expected, attributes_of(span, *expected.keys),
                 'an #open of -e "print 1" with trace_content: true must show its argv as the root\'s ' \
                 "input.value and what it printed as its output.value"
  end

  # @behavior OB-132
  def test_a_value_json_cannot_hold_shows_as_its_inspection
    span = export_span(recording.eval("Host::Audit.call(0.0 / 0)"), "Host::Audit/call")

    assert_equal '[["NaN"],{}]', span&.attributes&.fetch("input.value", nil),
                 "a guest's Host::Audit.call(0.0 / 0) with trace_content: true must show NaN as its inspection"
  end

  # @behavior OB-136
  def test_a_hash_keyed_by_nested_hashes_shows_its_key_quoted_once
    span = export_span(recording.eval('k = "x"; 12.times { k = { k => 0 } }; k'), "sandbox:invocation")
    key = 11.times.reduce("x") { |inner, _| { inner => 0 } }

    assert_equal JSON.generate({ key.inspect => 0 }), span&.attributes&.fetch("output.value", nil),
                 "an #eval answering a Hash keyed by 11 nested Hashes with trace_content: true must show the key as " \
                 "its inspection, quoted once however deep it nests"
  end

  # @behavior OB-139
  def test_hash_keys_of_one_text_each_show_their_value
    span = export_span(recording.eval('{ "a" => 1, a: 2, 1 => 3, "1" => 4 }'), "sandbox:invocation")

    assert_equal '{"a":1,":a":2,"1":3,"\\"1\\"":4}', span&.attributes&.fetch("output.value", nil),
                 "an #eval answering a Hash keyed by \"a\" and :a, and by 1 and \"1\", with trace_content: true " \
                 "must show every value, each later key of one text by its inspection"
  end

  # @behavior OB-141
  def test_hash_keys_no_inspection_tells_apart_keep_the_last_value
    execution = recording.eval("h = {}; 20.times { |i| h[0.0 / 0] = i }; h")
    output = export_span(execution, "sandbox:invocation")&.attributes&.fetch("output.value", nil)

    assert_equal [20, '{"NaN":0,"\\"NaN\\"":19}'], [execution.value.size, output],
                 "an #eval answering a Hash keyed by 20 NaNs with trace_content: true must answer all 20, and " \
                 "show the first under NaN and the last under its inspection, so no name grows with their number"
  end

  # @behavior OB-133
  def test_a_value_nested_as_deep_as_the_wire_allows_shows_whole
    execution = recording.eval("a = 1; 101.times { a = [a] }; Host::Audit.call(a)")
    input = export_span(execution, "Host::Audit/call")&.attributes&.fetch("input.value", nil)

    assert_equal [1, "[[#{"[" * 101}1#{"]" * 101}],{}]"], [execution.value, input],
                 "a guest's Host::Audit.call of 1 wrapped in 101 Arrays with trace_content: true must answer 1 " \
                 "and show all 101 Arrays as its input.value"
  end
end
