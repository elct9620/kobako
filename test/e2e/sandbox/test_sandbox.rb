# frozen_string_literal: true

require "test_helper"

# Kobako::Sandbox.new construction and option normalization.
#
# Sandbox.new constructs the wasmtime pipeline (Engine / Module / Store /
# Instance) against the test fixture wasm and normalizes its caps through
# SandboxOptions; the ABI-version probe and profile-floor check run here too.
# A run's captures live on the +Kobako::Execution+ it returns, not on the
# stateless Sandbox — exercised end-to-end against the real guest
# elsewhere. The per-channel cap itself is enforced inside the ext-owned WASI
# pipe.
class TestSandbox < Minitest::Test
  include GuestGuard

  FIXTURE_PATH = TestPaths.fixture("minimal_abi_ok.wat")
  ABSENT_ABI_FIXTURE_PATH = TestPaths.fixture("minimal.wasm")
  MISMATCH_ABI_FIXTURE_PATH = TestPaths.fixture("minimal_abi_mismatch.wat")
  MISTYPED_COMPONENT_PATH = TestPaths.fixture("component_mistyped_downcall.wat")

  def setup
    require_fixture(FIXTURE_PATH)
  end

  # @behavior S-001 RT-056
  def test_default_construction_exposes_wasm_path
    sandbox = Kobako::Sandbox.new(wasm_path: FIXTURE_PATH)

    assert_equal FIXTURE_PATH, sandbox.wasm_path
  end

  # Literal values, since the runtime is where every default comes from.
  # @behavior S-004 S-203 S-205 RT-009 RT-018
  def test_options_left_out_take_the_runtime_defaults
    defaults = { timeout: 60.0, cpu_timeout: nil, setup_timeout: 10.0, memory_limit: 4 << 20,
                 stdout_limit: 1 << 20, stderr_limit: 1 << 20, open_file_limit: 16, open_connection_limit: 6,
                 connection_limit: 50, profile: :hermetic, gvl: :hold, network: nil }

    assert_equal defaults, Kobako::Sandbox.new(wasm_path: FIXTURE_PATH).options.to_h,
                 "each option left out of Sandbox.new must take its default: a 60 s deadline, no cpu_timeout, " \
                 "10 s to set up, 4 MiB of memory, 1 MiB per output, 16 files, 6 open connections and 50 in " \
                 "all, the hermetic profile, holding the GVL, and the host's own network"
  end

  # Sandbox.new delegates cap normalization to SandboxOptions, whose
  # per-rule matrix (nil-disable, rejection, coercion) is
  # pinned ext-free in TestSandboxOptions; one witness reading every
  # cap back — with the Integer timeout observed as its coerced Float —
  # proves the normalized values flow through, so the matrix is not
  # re-pinned behind the ext.
  # @behavior S-002
  def test_caps_delegate_to_sandbox_options
    sandbox = Kobako::Sandbox.new(wasm_path: FIXTURE_PATH, timeout: 5, memory_limit: 2 << 20,
                                  stdout_limit: 100, stderr_limit: 200)

    assert_equal 5.0, sandbox.timeout
    assert_equal 2 << 20, sandbox.memory_limit
    assert_equal 100, sandbox.stdout_limit
    assert_equal 200, sandbox.stderr_limit
  end

  # The gvl scheduling mode normalizes through SandboxOptions and delegates
  # back on the Sandbox, same as the caps; its rejection is pinned ext-free
  # in TestSandboxOptions, so one witness
  # reading a non-default mode back proves the delegation flows through.
  # @behavior S-003
  def test_gvl_delegates_to_sandbox_options
    sandbox = Kobako::Sandbox.new(wasm_path: FIXTURE_PATH, gvl: :release)

    assert_equal :release, sandbox.gvl,
                 "gvl: :release through Sandbox.new must read back off #gvl, delegated to SandboxOptions"
  end

  # @behavior RT-059
  def test_missing_wasm_raises_guest_binary_not_found_error
    err = assert_raises(Kobako::GuestBinaryNotFoundError) do
      Kobako::Sandbox.new(wasm_path: "/nonexistent/kobako.wasm")
    end
    assert_match(/rake wasm:build/, err.message,
                 "a missing Guest Binary through Sandbox.new must name the build step that produces it")
  end

  # @behavior OC-028
  def test_eval_against_minimal_fixture_raises_trap_error_when_export_missing
    # The minimal_abi_ok.wat fixture passes construction but stubs only
    # the downcall — it has no allocator to take the request, so the eval
    # step raises Kobako::TrapError directly from the ext; `#eval` only
    # adds the verb prefix. The user-facing message attributes the
    # failure to the public verb (`Sandbox#eval`) rather than the
    # underlying ABI symbol. Real fixture-based E2E coverage lives in
    # test/e2e/.
    sandbox = Kobako::Sandbox.new(wasm_path: FIXTURE_PATH)
    err = assert_raises(Kobako::TrapError) { sandbox.eval("nil") }
    assert_match(/Sandbox#eval failed/, err.message)
  end

  # @behavior RT-006
  # Construction accepts a Guest Binary the host can call: its downcall
  # resolves under the host's kobako:abi/guest interface with the ABI's type.
  # minimal.wasm and component_abi_absent.wat export none, and
  # component_mistyped_downcall.wat exports one that takes no request. Each
  # is a deterministic artifact fault, so it surfaces at Sandbox.new as
  # Kobako::SetupError — never mid-invocation.
  def test_construction_rejects_guest_without_abi_version_export
    [ABSENT_ABI_FIXTURE_PATH, TestPaths.fixture("component_abi_absent.wat"), MISTYPED_COMPONENT_PATH].each do |path|
      require_fixture(path)

      err = assert_raises(Kobako::SetupError) do
        Kobako::Sandbox.new(wasm_path: path)
      end
      assert_match(%r{kobako:abi/guest@}, err.message,
                   "a Guest Binary exporting no downcall the host can call (#{File.basename(path)}) " \
                   "through Kobako::Sandbox.new must raise Kobako::SetupError naming the guest interface")
    end
  end

  # @behavior RT-007 RT-008
  # Both fixtures export their downcall under 9999.0.0, which WIT's semver
  # holds incompatible with the host's version, so the host cannot call it.
  # Repeated because the check is amortised per Guest Binary path: the
  # host checks before the pre-linked template enters its cache, so a
  # rejected artifact is never remembered as usable and the second
  # construction fails exactly like the first. Dropping the repetition would
  # leave that "not remembered" guarantee unwitnessed.
  def test_construction_rejects_guest_with_mismatched_abi_version
    [MISMATCH_ABI_FIXTURE_PATH, TestPaths.fixture("component_abi_mismatch.wat")].product([1, 2]) do |path, _|
      require_fixture(path)

      err = assert_raises(Kobako::SetupError) { Kobako::Sandbox.new(wasm_path: path) }
      assert_match(%r{kobako:abi/guest@}, err.message,
                   "an ABI-mismatched Guest Binary (#{File.basename(path)}) through Kobako::Sandbox.new " \
                   "must raise Kobako::SetupError naming the guest interface on every construction")
    end
  end

  # @behavior RT-471
  def test_construction_rejects_a_guest_that_frees_its_answers
    %w[minimal_post_return.wat component_post_return.wat].each do |fixture|
      err = assert_raises(Kobako::SetupError, "a Guest Binary with a post-return (#{fixture}) must not construct") do
        Kobako::Sandbox.new(wasm_path: TestPaths.fixture(fixture))
      end
      assert_match(/cabi_post_/, err.message,
                   "a Guest Binary refused for its post-return (#{fixture}) must be told that function is why")
    end
  end

  # @behavior S-130
  def test_eval_rejects_non_string_code
    sandbox = Kobako::Sandbox.new(wasm_path: FIXTURE_PATH)
    err = assert_raises(TypeError, "Sandbox#eval given nil must raise TypeError") { sandbox.eval(nil) }
    assert_match(/must be a String/, err.message)
  end

  # @behavior S-210
  def test_eval_refuses_source_whose_bytes_are_not_utf8
    sandbox = Kobako::Sandbox.new(wasm_path: TestPaths.data("kobako.wasm"))
    err = assert_raises(ArgumentError, "Sandbox#eval given bytes that are not UTF-8 must refuse them") do
      sandbox.eval("1 + \xFF".b)
    end
    assert_match(/must be UTF-8 text/, err.message)
    assert_equal 3, sandbox.eval("1 + 2".b).value,
                 "Sandbox#eval given UTF-8 bytes in a binary String must evaluate them as text"
  end

  # Sandbox#bind returns the Sandbox so binds chain — the Sandbox-tier proof
  # that #bind delegates to Catalog::Services rather than dropping the call
  # on the floor. Catalog::Services's own contract is pinned in
  # test/unit/catalog/test_services.rb.
  # @behavior SV-002
  def test_bind_returns_sandbox_for_chaining
    sandbox = Kobako::Sandbox.new(wasm_path: FIXTURE_PATH)

    assert_same sandbox, sandbox.bind("Foo::Bar", :member)
  end
end
