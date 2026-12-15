# frozen_string_literal: true

require "test_helper"

# E2E — what a sampled run keeps of its content through the real Guest
# Binary: nothing unless its sandbox records content, and then each Service
# call's and yield's arguments and result in wire bytes, the run's source,
# arguments, or argv, its result, and its output. The process setting is
# process state with no way back to unset, so each scenario that sets it
# runs in a child process.
class TestObservabilityContent < Minitest::Test
  include CallbackSpans
  include ChildProcess
  include E2eGuestHelper

  # A Service answering one call and yielding to a block once.
  class FetchesAndYields
    def fetch(_key) = 1

    def each
      yield "a"
    end
  end

  def sandbox(content)
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, trace_content: content)
    sandbox.bind("Fetch", FetchesAndYields.new)
  end

  def decoded(bytes) = Kobako::Codec::Decoder.decode(bytes)

  # @behavior OB-120
  def test_a_runs_content_stays_out_of_its_trace_unless_its_sandbox_records_content
    events = sandbox(nil).eval('Fetch.fetch("a")').events
    call, = span(events, "service:call")
    root, = span(events, "sandbox:invocation")

    assert_equal [{ target: "Fetch", method: "fetch" }, {}], [call&.payload, root&.payload],
                 "a Sandbox built without trace_content must record a Service call's target and method alone, " \
                 "and no source on the root"
  end

  # @behavior OB-121
  def test_a_sandbox_recording_content_keeps_a_service_calls_arguments_and_result
    call, call_exit = span(sandbox(true).eval('Fetch.fetch("a")').events, "service:call")

    assert_equal [[["a"], {}], 1], [decoded(call.payload.fetch(:arguments)), decoded(call_exit.payload.fetch(:result))],
                 "a Sandbox built with trace_content: true must record a Service call's arguments and its " \
                 "answer, each in wire bytes"
  end

  # @behavior OB-122
  def test_a_sandbox_recording_content_keeps_a_yields_arguments_and_result
    entry, exit = span(sandbox(true).eval("Fetch.each { |x| 2 }").events, "service:yield")

    assert_equal [["a"], 2], [decoded(entry.payload.fetch(:arguments)), decoded(exit.payload.fetch(:result))],
                 "a Sandbox built with trace_content: true must record what a Service yields to the guest's " \
                 "block and what the block answers, each in wire bytes"
  end

  # @behavior OB-123
  def test_a_sandbox_recording_content_keeps_an_evaluations_source_and_what_it_answered
    script = 'print "hi"; 3'
    entry, exit = span(sandbox(true).eval(script).events, "sandbox:invocation")

    assert_equal [script, 3, "hi"],
                 [entry.payload[:source], decoded(exit.payload.fetch(:result)), exit.payload[:stdout]],
                 "a Sandbox built with trace_content: true must record an #eval's script on its root entry, " \
                 "and its answer in wire bytes and what it printed on its root exit"
  end

  # The root entry of the process a Sandbox#open of +argv+ on +recording+
  # ran, once it ended.
  def process_root(recording, *argv)
    waiter = recording.open(*argv, in: :null, out: :capture, err: :capture).last
    assert waiter.join(Handshake::MAX_WAIT), "the process never ended within #{Handshake::MAX_WAIT} s"
    span(waiter.value.execution.events, "sandbox:invocation").first
  end

  # @behavior OB-124
  def test_a_sandbox_recording_content_keeps_a_runs_arguments_and_a_processs_argv
    recording = sandbox(true).preload(code: "Answer = ->(n) { n }", name: "Answer")
    run, = span(recording.run(:Answer, 1).events, "sandbox:invocation")
    process = process_root(recording, "-e", "1")

    assert_equal [[[1], {}], %w[-e 1]], [decoded(run.payload.fetch(:arguments)), process.payload[:argv]],
                 "a Sandbox built with trace_content: true must record a #run's arguments in wire bytes and an " \
                 "#open's argv on each root entry"
  end

  # @behavior OB-125
  def test_a_content_field_past_4096_bytes_is_left_out_of_its_event_and_counted
    call, = span(sandbox(true).eval('Fetch.fetch("x" * 5000)').events, "service:call")

    assert_equal [false, 1], [call.payload.key?(:arguments), call.payload[:dropped_fields]],
                 "a Service call handed a 5000-byte String must leave its arguments out and count one dropped field"
  end

  # @behavior OB-126
  def test_a_source_or_an_output_past_the_cap_keeps_its_first_bytes
    script = "# #{"a" * 4100}\nprint 'b' * 5000"
    entry, exit = span(sandbox(true).eval(script).events, "sandbox:invocation")

    assert_equal [script.byteslice(0, 4096), "b" * 4096], [entry.payload[:source], exit.payload[:stdout]],
                 "an #eval of a 5000-byte script printing 5000 bytes must keep the first 4096 bytes of each"
  end

  # @behavior OB-127
  def test_a_sandboxs_content_setting_replaces_the_process_default
    script = <<~RUBY
      require "kobako"
      Kobako.trace_content = true
      sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), sample_rate: 1.0, trace_content: false)
      print sandbox.eval("1").events.first.payload.key?(:source)
    RUBY

    assert_equal "false", run_ruby(script),
                 "a Sandbox built with trace_content: false must record no source while Kobako.trace_content is true"
  end

  # @behavior OB-128
  def test_a_content_setting_other_than_true_or_false_is_refused
    script = <<~RUBY
      require "kobako"
      refused = begin Kobako.trace_content = "yes"; rescue TypeError => e then e.class end
      print refused, " ", Kobako.trace_content
    RUBY

    assert_equal "TypeError false", run_ruby(script),
                 'Kobako.trace_content = "yes" must raise TypeError and leave content unrecorded'
  end
end
