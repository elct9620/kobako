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
    handled = RuntimeError.new("the Host App's own failure")
    outside = refused_run
    inside = refused_run_while_handling(handled)

    assert_equal [["Sandbox#run failed: payload exceeds the 16 MiB limit", nil, nil], [handled, nil]],
                 [[outside.message, outside.cause, outside.execution], [inside.cause, inside.execution]],
                 "Sandbox#run with arguments past the 16 MiB message cap must raise a TrapError naming the " \
                 "verb and no Execution, whose cause is what the Host App was handling: none outside a " \
                 "rescue, the rescued error inside one"
  end

  private

  def refused_run
    assert_raises(Kobako::TrapError) { @fixture_sandbox.run(:Worker, "x" * ((16 << 20) + 1)) }
  end

  def refused_run_while_handling(error)
    raise error
  rescue error.class
    refused_run
  end
end
