# frozen_string_literal: true

require "test_helper"
require "support/keeps_files_in_hash"
require "support/extension_fixtures"

# E2E — the #install mechanism through real mruby. A guest `Storage`
# idiom whose pure methods run in-guest and whose I/O dispatches to a host
# backend, the backend resolved either fixed or fresh-per-invocation,
# install refused after the seal, and I/O failing closed when no backend is
# bound.
#
# The File source and KeepsFilesInHash backend are illustrative fixtures —
# kobako ships no concrete Extension.
class TestE2EInstall < Minitest::Test
  include E2eGuestHelper
  include ExtensionFixtures

  # @behavior EX-005 EX-006
  def test_pure_method_is_local_and_io_dispatches_to_the_backend
    sandbox = install_file(object: KeepsFilesInHash.new)

    assert_equal "dir/a.txt", sandbox.eval('Storage.join("dir", Storage.basename("x/a.txt"))').value,
                 "a pure File method must run in-guest through #install"
    assert_equal "hello", sandbox.eval('Storage.write("a.txt", "hello"); Storage.read("a.txt")').value,
                 "a File I/O method must dispatch to the bound backend"
  end

  # @behavior EX-021
  def test_fixed_backend_persists_across_invocations
    sandbox = install_file(object: KeepsFilesInHash.new)

    sandbox.eval('Storage.write("k", "v1")')
    assert_equal "v1", sandbox.eval('Storage.read("k")').value,
                 "a fixed backend is one object across invocations, so a write persists"
  end

  # @behavior EX-022
  def test_callable_backend_is_isolated_per_invocation
    sandbox = install_file(provider: -> { KeepsFilesInHash.new })

    sandbox.eval('Storage.write("k", "v1")')
    refute sandbox.eval('Storage.exist?("k")').value,
           "a callable backend is fresh each invocation, so a write cannot leak"
  end

  # @behavior EX-005
  def test_open_eager_slurps_then_serves_the_buffer_locally
    sandbox = install_file(object: KeepsFilesInHash.new)

    assert_equal "line", sandbox.eval('Storage.write("log", "line"); Storage.open("log") { |f| f.read }').value,
                 "Storage.open serves the eager-slurped buffer in-guest"
  end

  # @behavior EX-019 EX-020 EX-042
  # A callable provider that raises surfaces its own error class (not a
  # Kobako error) and leaves the guest unrun; resolution being per-invocation,
  # the next invocation whose provider succeeds runs normally.
  def test_raising_provider_surfaces_its_own_error_then_recovers_next_invocation
    sandbox = install_file(provider: raise_once_provider)

    assert_raises(RuntimeError, "a raising provider must propagate its own error class through #eval") do
      sandbox.eval('$stdout.write("ran")')
    end
    assert_equal "v", sandbox.eval('Storage.write("k", "v"); Storage.read("k")').value,
                 "per-invocation resolution must let the next invocation run once the provider succeeds"
  end

  # @behavior EX-019
  # A process resolves its backends on the caller's Thread, as #eval does,
  # so a raising provider fails #open itself, handing the caller nothing.
  def test_raising_provider_fails_open_before_any_pipe
    sandbox = install_file(provider: raise_once_provider)

    assert_raises(RuntimeError, "a raising provider must propagate its own error class from #open itself") do
      sandbox.open("-e", "1")
    end
  end

  # @behavior EX-047
  # Backends resolve before the guest starts, so a provider failure leaves
  # the guest's first statement unreached.
  def test_a_raising_provider_stops_the_invocation_before_guest_code_runs
    ran = []
    sandbox = install_file(provider: -> { raise "backend unavailable" })
    sandbox.bind("Probe::Ran", -> { ran << true })

    assert_raises(RuntimeError) { sandbox.eval("Probe::Ran.call") }
    assert_empty ran, "a provider raising through #eval must stop the invocation before any guest code runs"
  end

  # @behavior EX-028
  # Composition is fixed at setup so every invocation ships the same
  # idioms; the refusal names the invocation that closed it rather than
  # reading as a malformed Extension.
  def test_install_after_first_invocation_raises
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.eval("1")

    err = assert_raises(FrozenError) { sandbox.install(file_extension(object: KeepsFilesInHash.new)) }
    assert_match(/after first Sandbox invocation/, err.message)
  end

  # @behavior EX-029
  # Walks the real install -> #eval seam, where the invocation itself
  # seals the Extension registry — the unit suite reaches the same check
  # only by calling seal! in isolation, which cannot show that the guest
  # never starts.
  def test_unmet_dependency_raises_before_the_guest_runs_naming_it
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.install(Kobako::Extension.new(name: :Storage, source: FILE_SOURCE, depends_on: [:Errno]))

    err = assert_raises(ArgumentError) { sandbox.eval('$stdout.write("ran")') }
    assert_match(/:Errno/, err.message,
                 "an unmet depends_on must raise at the first invocation, naming the missing Extension")
  end

  # @behavior EX-027
  # With depends_on satisfied, both Extensions' snippets replay before
  # the guest runs, so the dependent's method body resolves the depended-on
  # Extension's constant at call time. Installed dependent-first to witness
  # that depends_on asserts presence, not replay order.
  def test_satisfied_dependency_composes_so_the_guest_cross_references_at_call_time
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.install(
      Kobako::Extension.new(name: :Status, source: DEPENDENT_SOURCE, depends_on: [:Errno]),
      Kobako::Extension.new(name: :Errno, source: ERRNO_SOURCE)
    )

    assert_equal 2, sandbox.eval("Status.missing_code").value,
                 "a satisfied depends_on must let the guest run and resolve the depended-on " \
                 "Extension's constant at call time, independent of install order"
  end

  # @behavior EX-007 EX-008
  def test_without_a_backend_pure_methods_run_and_io_fails_closed
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.install(Kobako::Extension.new(name: :Storage, source: FILE_SOURCE))

    assert_equal "a/b", sandbox.eval('Storage.join("a", "b")').value,
                 "a pure method runs even with no backend bound"
    assert_raises(Kobako::ServiceError,
                  "a privileged method must fail closed as an undefined-target ServiceError " \
                  "when no backend is bound for the idiom") do
      sandbox.eval('Storage.read("x")')
    end
  end

  private

  # A provider that raises on its first resolution and yields a working
  # backend thereafter, so a test can drive the transient-failure-then-
  # recovery path across two invocations.
  def raise_once_provider
    attempts = [0]
    lambda do
      attempts[0] += 1
      raise "backend unavailable" if attempts[0] == 1

      KeepsFilesInHash.new
    end
  end

  def file_extension(object: nil, provider: nil)
    Kobako::Extension.new(
      name: :Storage,
      source: FILE_SOURCE,
      backend: Kobako::Extension::Backend.new(path: "Storage", object: object, provider: provider)
    )
  end

  def install_file(object: nil, provider: nil)
    Kobako::Sandbox.new(wasm_path: REAL_WASM).install(file_extension(object: object, provider: provider))
  end
end
