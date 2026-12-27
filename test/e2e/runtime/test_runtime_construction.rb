# frozen_string_literal: true

require "test_helper"

require "fileutils"
require "tmpdir"

# E2E — every way an artifact can fail to become a Sandbox's runtime is a
# construction failure: one that cannot be read, one the engine cannot
# link, one it cannot instantiate. None of them reaches an invocation, so
# none is attributed as one of its outcomes.
class TestRuntimeConstruction < Minitest::Test
  include GuestGuard

  def setup
    require_native_ext
  end

  # A directory stands where the artifact should be: the path exists, so
  # this is not the absent-artifact case, but nothing can read it as one.
  # Each pairs the artifact with the step its message names, so a case
  # failing earlier than the step it stands for does not pass for it.
  UNCONSTRUCTABLE = {
    "an artifact that cannot be read" => [TestPaths.fixture(""), /failed to read/],
    "an artifact the engine cannot link" => [TestPaths.fixture("minimal_unlinkable.wat"),
                                             /failed to resolve import/],
    "an artifact the engine cannot instantiate" => [TestPaths.fixture("minimal_uninstantiable.wat"),
                                                    /error while executing/]
  }.freeze

  # @behavior RT-063
  def test_an_artifact_that_cannot_become_a_runtime_is_a_construction_failure
    UNCONSTRUCTABLE.each do |artifact, (path, step)|
      err = assert_raises(Kobako::SetupError, "#{artifact} through Sandbox.new must fail construction") do
        Kobako::Sandbox.new(wasm_path: path)
      end
      assert_match step, err.message, "#{artifact} must fail at the step it stands for"
    end
  end

  # @behavior RT-474
  def test_a_construction_a_trap_stopped_carries_the_trap_reason
    err = assert_raises(Kobako::SetupError) do
      Kobako::Sandbox.new(wasm_path: TestPaths.fixture("minimal_uninstantiable.wat"))
    end

    assert_match(/error while executing.*unreachable/m, err.message,
                 "Sandbox.new over a guest whose start function traps must say why it trapped, not only where")
  end

  # The same name in two directories, the second a guest of another ABI
  # version, so building over it again would only pass by the first's file.
  # @behavior RT-473
  def test_a_relative_wasm_path_names_the_file_of_each_working_directory
    build_beside("minimal_abi_ok.wat")

    assert_raises(Kobako::SetupError, "Sandbox.new over a relative wasm_path must read the file of the working " \
                                      "directory it is given in, not the one an earlier Sandbox read") do
      build_beside("minimal_abi_mismatch.wat")
    end
  end

  # The unlinkable core module and component each ask the host for one name
  # beyond the ABI's imports; the host answering it on either profile would
  # mean the guest can reach something besides WASI and those imports.
  # @behavior RT-064
  def test_the_host_links_nothing_beyond_the_abi_import_on_either_profile
    unlinkable = { "minimal_unlinkable.wat" => /failed to resolve import/,
                   "component_unlinkable.wat" => /matching implementation was not found/ }
    unlinkable.to_a.product(%i[permissive hermetic]) do |(artifact, refusal), profile|
      err = assert_raises(Kobako::SetupError) do
        Kobako::Sandbox.new(wasm_path: TestPaths.fixture(artifact), profile:)
      end
      assert_match(refusal, err.message,
                   "a Sandbox built #{profile} from #{artifact} must link no host import beyond the ones " \
                   "the ABI names")
    end
  end

  private

  # Build a Sandbox over +fixture+ by one relative name, from a working
  # directory of its own.
  def build_beside(fixture)
    Dir.mktmpdir do |dir|
      FileUtils.cp(TestPaths.fixture(fixture), File.join(dir, "relative_probe.wat"))
      Dir.chdir(dir) { Kobako::Sandbox.new(wasm_path: "relative_probe.wat") }
    end
  end
end
