# frozen_string_literal: true

require "test_helper"

# Host pre-flight coverage for Kobako::Sandbox#run: each malformed call
# raises a standard Ruby exception synchronously, before any guest
# involvement — a minimal ABI fixture stands in for the Guest Binary so
# these cases run without it. Guest-driven #run behavior lives in
# test_run.rb.
class TestSandboxRunPreflight < Minitest::Test
  include GuestGuard

  FIXTURE_PATH = TestPaths.fixture("minimal_abi_ok.wat")
  UNFRAMED_PATH = TestPaths.fixture("minimal_unframed_outcome.wat")

  def setup
    require_fixture(FIXTURE_PATH)
    @fixture_sandbox = Kobako::Sandbox.new(wasm_path: FIXTURE_PATH)
  end

  # @behavior S-092
  def test_target_must_be_symbol_or_string
    err = assert_raises(TypeError) { @fixture_sandbox.run(42) }
    assert_match(/Symbol or String/, err.message)
  end

  # @behavior S-093
  def test_target_must_match_constant_pattern
    err = assert_raises(ArgumentError) { @fixture_sandbox.run(:lowercase) }
    assert_match(/must be a Ruby constant name/, err.message,
                 "#run with a lowercase entrypoint must be refused at pre-flight, naming the constraint")
  end

  # @behavior S-094
  # An entrypoint is looked up as one top-level constant, so a nested
  # name is refused at pre-flight rather than resolving to something.
  def test_target_rejects_double_colon_segmented_name
    err = assert_raises(ArgumentError) { @fixture_sandbox.run("Outer::Inner") }
    assert_match(/must be a Ruby constant name/, err.message,
                 "#run with a '::'-joined entrypoint must be refused at pre-flight, naming the constraint")
  end

  # @behavior S-175
  # mruby refuses to intern a name of 65535 bytes or more, so the longest
  # name it can hold is the last one pre-flight lets through.
  def test_target_rejects_a_name_longer_than_a_symbol_holds
    err = assert_raises(ArgumentError) { @fixture_sandbox.run("A#{"b" * 65_534}") }
    assert_match(/must be a Ruby constant name/, err.message,
                 "#run with a 65535-byte constant name must be refused at pre-flight, naming the constraint")
  end

  # @behavior S-095
  # Legitimate Handles only surface through error fields, so one the
  # caller constructed can only have been smuggled — refusing it at
  # pre-flight keeps the wire layer from ever seeing one here.
  def test_args_must_not_contain_handle
    handle = Kobako::Handle.restore(1)
    err = assert_raises(ArgumentError) { @fixture_sandbox.run(:Worker, handle) }
    assert_match(/Handle/, err.message)
  end

  # @behavior S-096
  # The keyword position is walked separately from the positional one,
  # so a guard covering only the latter would leave this way in open.
  def test_kwargs_values_must_not_contain_handle
    handle = Kobako::Handle.restore(1)
    err = assert_raises(ArgumentError) { @fixture_sandbox.run(:Worker, env: handle) }
    assert_match(/Handle/, err.message)
  end

  # @behavior S-097
  def test_kwargs_keys_must_be_symbols
    err = assert_raises(TypeError) { @fixture_sandbox.run(:Worker, **{ "bad" => 1 }) }
    assert_match(/keyword argument keys must be Symbols/, err.message)
  end

  # @behavior S-068 S-312
  def test_a_run_refused_before_it_starts_names_its_verb_and_keeps_its_callers_cause
    host_error = RuntimeError.new("the host app's own failure")
    outside = trap_before_running
    inside = while_handling(host_error) { [trap_before_running, *traps_after_running] }

    assert_equal [["Sandbox#run failed: message exceeds the size limit", nil, nil], nil, [host_error] * 3],
                 [[outside.message, outside.cause, outside.execution], inside.first.execution, inside.map(&:cause)],
                 "Sandbox#run with arguments past the 16 MiB message cap must raise a TrapError naming the verb " \
                 "and no Execution, whose cause is what the host app was handling: none outside a rescue, the " \
                 "rescued error inside one, as a guest writing no outcome or an unframeable one traps there"
  end

  # @behavior S-316
  def test_a_sandbox_whose_registrations_pass_the_cap_names_them_on_every_invocation
    @fixture_sandbox.preload(code: "# #{"x" * (16 << 20)}", name: :Oversized)
    messages = Array.new(2) { assert_raises(Kobako::TrapError) { @fixture_sandbox.run(:Worker, 1) }.message }

    assert_equal ["Sandbox#run failed: the preloaded snippets, bound Services, and flags exceed the message size " \
                  "limit"] * 2, messages,
                 "a Sandbox whose preloaded snippets pass the 16 MiB message cap must refuse each #run naming " \
                 "what was registered, not the run's small argument"
  end

  private

  def trap_before_running
    assert_raises(Kobako::TrapError) { @fixture_sandbox.run(:Worker, "x" * ((16 << 20) + 1)) }
  end

  # The traps of a guest writing no outcome, and of one writing an outcome
  # the envelope cannot frame.
  def traps_after_running
    require_fixture(UNFRAMED_PATH)
    sandbox = Kobako::Sandbox.new(wasm_path: UNFRAMED_PATH).preload(code: "Worker = 1", name: :Worker)
    [assert_raises(Kobako::TrapError) { sandbox.eval("nil") },
     assert_raises(Kobako::TrapError) { sandbox.run(:Worker) }]
  end

  # What the block answers, run inside the host app's rescue of +error+.
  def while_handling(error)
    raise error
  rescue error.class
    yield
  end
end
