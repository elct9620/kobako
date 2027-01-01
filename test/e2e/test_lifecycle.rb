# frozen_string_literal: true

require "test_helper"

# E2E — the Sandbox reuse and isolation journeys:
# setup-once / run-many Sandbox reuse, per-submission isolation,
# per-request expression evaluation, and the preload + dispatch-many worker
# pattern through real mruby.
class TestE2ELifecycle < Minitest::Test
  include E2eGuestHelper

  # ── Host App developer integrates kobako into an existing service ──
  #
  # Setup-once / run-many pattern; same Sandbox resets
  # capability state between #run calls; Service objects bound at setup
  # time remain active across runs without re-registration.

  # @behavior S-012 J-013
  def test_j02_setup_once_run_many_with_persistent_service_bindings
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.bind("Data::Fetch", ->(id) { "record:#{id}" })

    a = sandbox.eval('Data::Fetch.call("a")').value
    b = sandbox.eval('Data::Fetch.call("b")').value

    assert_equal "record:a", a, "a Service bound at setup must answer the first #eval"
    assert_equal "record:b", b, "a Service bound at setup must still answer a later #eval without re-binding"
  end

  # Each invocation executes against the canonical boot state, so guest
  # runtime state mutated by one cannot survive into the next — the invariant
  # a single preloaded Sandbox reused across many requests depends on. The
  # Probe returns the global it observed at entry and then sets it, so a leak
  # would make the second invocation observe `true` instead of `nil`.
  # @behavior S-014
  def test_j02_reused_sandbox_does_not_leak_guest_globals_between_runs
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.preload(code: "Probe = ->(*_a, **_k) { s = $leak; $leak = true; s }", name: :Probe)

    first = sandbox.run(:Probe).value
    second = sandbox.run(:Probe).value

    assert_nil first, "the first #run on a fresh Sandbox must observe an unset guest global"
    assert_nil second,
               "a second #run on a reused Sandbox must not observe the prior #run's guest global mutation"
  end

  # The developer reads the run's Execution#stdout for guest
  # puts/print output AND the script's return value comes through the outcome
  # envelope. Both channels are independently observable.
  # @behavior S-023 J-014
  def test_j02_stdout_and_return_value_independently_observable
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

    execution = sandbox.eval(<<~RUBY)
      puts "diagnostic"
      42
    RUBY

    assert_equal 42, execution.value,
                 "a script that also prints through #eval must return its last expression as Execution#value"
    assert_includes execution.stdout, "diagnostic",
                    "guest puts through #eval must be captured in the run's Execution#stdout"
  end

  # ── Teaching platform evaluates student submissions in isolation ──
  #
  # Each submission runs in a fresh Sandbox; a failing
  # submission must not affect another submission. No submission can read
  # another submission's guest output.

  # @behavior S-017
  def test_j03_fresh_sandbox_per_submission_isolates_failure
    crashing_sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    surviving_sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

    assert_raises(Kobako::SandboxError) do
      crashing_sandbox.eval('raise "buggy submission"')
    end

    result = surviving_sandbox.eval("1 + 1").value

    assert_equal 2, result,
                 "a script crashing one Sandbox through #eval must not affect #eval on another Sandbox"
  end

  # ── No-code platform evaluates user-defined expressions per request ──
  #
  # Per-tenant Sandbox; each event triggers a Sandbox#eval
  # with a user expression; expression result drives downstream logic.

  # @behavior S-040 J-015
  def test_j04_user_expression_evaluates_to_value_for_filter_logic
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.bind("Event::Amount", -> { 150 })

    pass_branch = sandbox.eval("Event::Amount.call > 100").value
    fail_branch = sandbox.eval("Event::Amount.call > 1000").value

    assert_equal true,  pass_branch, "a satisfied user expression through #eval must return true"
    assert_equal false, fail_branch, "an unsatisfied user expression through #eval must return false"
  end

  # Host App preloads a worker and dispatches many invocations: the
  # setup-once / dispatch-many pattern using #preload + #run. Per-invocation isolation means no state leaks between
  # successive #run calls on the same Sandbox.
  # @behavior S-053 S-140 J-016
  def test_j07_preload_worker_and_dispatch_many_requests
    sandbox = Kobako::Sandbox.new
    # An mruby C API limitation lands kwargs as a trailing positional Hash, so
    # entrypoints take a Hash parameter and unpack it themselves (see
    # test/e2e/sandbox/test_run.rb).
    sandbox.preload(
      code: "class Worker; def self.call(req, opts = {}); req * (opts[:multiplier] || 1); end; end",
      name: :Worker
    )

    assert_equal [2, 9, 20],
                 [sandbox.run(:Worker, 2), sandbox.run(:Worker, 3, multiplier: 3),
                  sandbox.run(:Worker, 4, multiplier: 5)].map(&:value),
                 "a worker preloaded once through #preload must answer each #run for that request's own " \
                 "arguments and keywords"
  end

  # #run and #eval interleave freely on the same Sandbox;
  # both verbs replay the snippet table from a fresh mrb_state.
  # @behavior S-015
  def test_j07_eval_and_run_interleave_with_isolated_state
    sandbox = Kobako::Sandbox.new
    sandbox.preload(code: "Worker = ->(n) { n * n }", name: :Worker)

    assert_equal 16, sandbox.run(:Worker, 4).value
    assert_equal 16, sandbox.eval("Worker.call(3) + 7").value
    assert_equal 25, sandbox.run(:Worker, 5).value
  end

  # The caller reads the result off the returned Execution, not off the
  # reusable Sandbox, so the Sandbox holds no per-invocation state a
  # concurrent eval could observe.
  # @behavior S-064
  def test_eval_returns_a_frozen_execution_bundling_value_and_observables
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

    execution = sandbox.eval('puts "trace"; 6 * 7')

    assert_instance_of Kobako::Execution, execution,
                       "#eval through the real guest must return a Kobako::Execution"
    assert_predicate execution, :frozen?,
                     "the returned Execution must be frozen so a later run cannot mutate it"
    assert_equal 42, execution.value, "Execution#value carries the run's last-expression value"
    assert_instance_of Kobako::Usage, execution.usage, "Execution#usage carries the run's usage"
    assert_includes execution.stdout, "trace", "Execution#stdout carries the run's captured output"
  end

  # A rescue reads the pre-failure captures off the raised error's Execution
  # exactly as a successful caller reads the return value.
  # @behavior S-065 S-138
  def test_failed_run_carries_its_execution_on_the_raised_error
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

    error = assert_raises(Kobako::SandboxError) { sandbox.eval('puts "partial"; raise "boom"') }
    execution = error.execution

    assert_instance_of Kobako::Execution, execution,
                       "a failed run's error must carry its Execution on #execution"
    assert_nil execution.value, "Execution#value is nil on a failed run (captures/usage only)"
    assert_includes execution.stdout, "partial", "carried Execution holds output written pre-failure"
  end

  # An empty capture is an empty UTF-8 String rather than nil, so a Host App
  # reads a silent run without a nil guard.
  # @behavior S-022
  def test_silent_run_has_empty_captures
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

    execution = sandbox.eval("1 + 1")

    assert_equal "", execution.stdout
    assert_equal "", execution.stderr
    assert_equal Encoding::UTF_8, execution.stdout.encoding
    refute_predicate execution, :stdout_truncated?
    refute_predicate execution, :stderr_truncated?
  end

  # @behavior S-166
  def test_evaluating_source_with_no_expression_answers_nothing
    assert_nil Kobako::Sandbox.new(wasm_path: REAL_WASM).eval("").value,
               "source with no expression through #eval must answer nil"
  end
end
