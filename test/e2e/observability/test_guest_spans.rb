# frozen_string_literal: true

require "test_helper"

# E2E — the spans a guest marks itself with Kobako.instrument through the
# real Guest Binary: what each records, what a failing block leaves, what a
# payload may not carry, and how a guest span closes when the run is cut
# short or a request it sent outlives no block.
class TestObservabilityGuestSpans < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  def sampled_sandbox(**) = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, **)

  def guest_spans(events) = events.select { |event| event.name == "guest:instrument" }

  def exit_of(events) = guest_spans(events).find { |event| event.phase == :exit }

  # @behavior OB-044
  def test_an_instrument_call_opens_a_span_under_the_guest_with_its_label
    events = sampled_sandbox.eval('Kobako.instrument("parse", rows: 2) { 1 }').events
    guest = events.find { |event| event.name == "sandbox:guest" }
    entry = guest_spans(events).first

    assert_equal [guest.id, { label: "parse" }], [entry&.parent_id, entry&.payload],
                 "a guest's Kobako.instrument(\"parse\", rows: 2) on a sampled Sandbox must open a " \
                 "guest:instrument entry under sandbox:guest carrying label: \"parse\""
  end

  # @behavior OB-045
  def test_a_guest_spans_exit_carries_the_payload_the_block_left
    script = 'Kobako.instrument("parse", rows: 2) { |payload| payload[:parsed] = 3; payload[:ratio] = 1.5 }'

    assert_equal({ rows: 2, parsed: 3, ratio: 1.5 }, exit_of(sampled_sandbox.eval(script).events)&.payload,
                 "a guest's instrument block setting parsed: 3 and ratio: 1.5 on a payload of rows: 2 must " \
                 "close its guest:instrument span carrying all three")
  end

  # A key whose +to_s+ raises, handed in the payload or added in the block.
  UNREADABLE = {
    payload: 'Kobako.instrument("x", ok: 1, key => 1) { 42 }',
    block: 'Kobako.instrument("x") { |payload| payload[:ok] = 1; payload[key] = 1; 42 }'
  }.transform_values { |script| %(key = Object.new; def key.to_s = raise("unreadable"); #{script}) }

  # @behavior OB-059
  def test_an_instrument_field_that_cannot_be_read_is_left_out_and_counted
    answers = UNREADABLE.transform_values do |script|
      execution = sampled_sandbox.eval(script)
      [execution.value, exit_of(execution.events)&.payload]
    end

    assert_equal({ payload: [42, { ok: 1, dropped_fields: 1 }], block: [42, { ok: 1, dropped_fields: 1 }] }, answers,
                 "a guest's Kobako.instrument whose payload, or block, holds ok: 1 and a key whose to_s raises must " \
                 "still run the block, answer 42, and close its guest:instrument span with ok: 1 and dropped_fields: 1")
  end

  # @behavior OB-101
  def test_an_instrument_label_or_field_utf8_cannot_spell_keeps_its_text
    execution = sampled_sandbox.eval('Kobako.instrument("x\xff") { |payload| payload["k\xff"] = "v\xff"; 42 }')
    entry = guest_spans(execution.events).find { |event| event.phase == :entry }

    assert_equal [42, { label: "x�" }, { k�: "v�" }],
                 [execution.value, entry&.payload, exit_of(execution.events)&.payload],
                 "a guest's Kobako.instrument(\"x\\xff\") whose block adds the key \"k\\xff\" with the value " \
                 "\"v\\xff\" must answer 42, and its guest:instrument span carry that label and field in UTF-8, " \
                 "each byte UTF-8 cannot spell replaced"
  end

  # @behavior OB-046
  def test_an_instrument_call_answers_its_blocks_value_in_a_run_left_out_of_the_sample
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 0.0)

    assert_equal 42, sandbox.eval('Kobako.instrument("x") { 42 }').value,
                 "a guest's Kobako.instrument(\"x\") { 42 } on a Sandbox with sample_rate: 0.0 must answer 42"
  end

  RAISE_IN_A_SPAN = <<~RUBY
    begin
      Kobako.instrument("x") { raise "boom" }
    rescue => e
      [e.class.to_s, e.message]
    end
  RUBY

  # @behavior OB-047
  def test_a_failing_instrument_block_closes_its_span_with_the_exception
    events = sampled_sandbox.eval(RAISE_IN_A_SPAN).events

    assert_equal %w[RuntimeError boom], exit_of(events)&.payload&.fetch(:exception, nil),
                 "a guest's instrument block raising RuntimeError, 'boom' must close its guest:instrument span " \
                 "with that class and message"
  end

  # @behavior OB-048
  def test_a_failing_instrument_block_raises_its_exception_again
    assert_equal %w[RuntimeError boom], sampled_sandbox.eval(RAISE_IN_A_SPAN).value,
                 "a guest rescuing around Kobako.instrument must receive the RuntimeError, 'boom' its block raised"
  end

  RESERVED_KEY = <<~RUBY
    ran = false
    begin
      Kobako.instrument("x", %<key>p => 1) { ran = true }
    rescue ArgumentError
      ran ? :ran : :refused
    end
  RUBY

  # @behavior OB-049
  def test_an_instrument_payload_naming_a_key_kobako_writes_is_refused
    %w[label exception forced dropped_fields kobako.event].each do |key|
      assert_equal :refused, sampled_sandbox.eval(format(RESERVED_KEY, key:)).value,
                   "a guest's Kobako.instrument with the payload key #{key.inspect} must raise ArgumentError " \
                   "before its block runs"
    end
  end

  # @behavior OB-055
  def test_a_guest_span_still_open_when_the_run_times_out_closes_as_forced
    sandbox = sampled_sandbox(timeout: 0.05)
    error = assert_raises(Kobako::TimeoutError) { sandbox.eval('Kobako.instrument("spin") { loop {} }') }

    assert_equal({ forced: true }, exit_of(error.execution.events)&.payload,
                 "a guest looping inside Kobako.instrument past the timeout must close its guest:instrument " \
                 "span marked forced: true")
  end

  KEPT_RESPONSE = <<~RUBY
    response = Kobako.instrument("fetch") { Net::HTTP.new("127.0.0.1", %<port>d).get("/greeting?lang=en") }
    response.code
  RUBY

  # @behavior OB-057
  def test_an_http_request_inside_an_instrument_block_closes_before_the_blocks_span
    with_http_peer do |port, _requests, mock|
      events = http_sandbox(port, network: mock).eval(format(KEPT_RESPONSE, port:)).events
      order = events.select { |event| event.phase == :exit }.map(&:name) & %w[net:http_request guest:instrument]

      assert_equal %w[net:http_request guest:instrument], order,
                   "a guest keeping the response of a request it sent inside Kobako.instrument must record " \
                   "the net:http_request exit before the guest:instrument exit"
    end
  end
end
