# frozen_string_literal: true

require "test_helper"
require "digest"
require "fileutils"
require "tmpdir"

# A Guest Binary built for preview1, a core module, runs through the same
# Sandbox as a component, its WASI calls reaching the host's WASI 0.2.
class TestPreview1Guest < Minitest::Test
  include GuestGuard
  include RuntimeOptions
  include PrivateCacheRoot

  HELD_DIRECTORY_PATH = TestPaths.fixture("minimal_held_directory.wat")
  COMMAND_PATH = TestPaths.fixture("minimal_command.wat")
  ERRNO_ACCES = 2

  def setup
    require_fixture(HELD_DIRECTORY_PATH)
    require_fixture(COMMAND_PATH)
    @host = Dir.mktmpdir("kobako-preview1-guest")
    FileUtils.mkdir_p(File.join(@host, "dir"))
    File.write(File.join(@host, "dir", "inner"), "")
  end

  def teardown
    TestPaths.remove_host_directory(@host)
  end

  # The fixture opens dir/inner beneath the Mount and answers that open's
  # errno; only the Policy's refusal can turn it into EACCES.
  # @behavior RT-451
  def test_a_preview1_guest_reaches_a_mount_through_its_policy
    errnos = [->(_, _) { true }, ->(at, _) { at != "/dir/inner" }].map do |policy|
      Kobako::Sandbox.new(wasm_path: HELD_DIRECTORY_PATH)
                     .mount("/", Kobako::Filesystem::Bind.new(@host), access: :read, &policy).eval("").value
    end

    assert_equal [0, ERRNO_ACCES], errnos,
                 "a core module built for preview1 opening dir/inner beneath a Mount through Sandbox#eval " \
                 "must open it, and answer EACCES once the Mount's Policy refuses that path"
  end

  # The fixture's _start writes `go`, so output holding only the downcall's
  # `hi` shows _start never ran.
  # @behavior RT-452
  def test_a_preview1_command_answers_through_its_downcall_alone
    execution = Kobako::Sandbox.new(wasm_path: COMMAND_PATH).eval("")

    assert_equal [nil, "hi"], [execution.value, execution.stdout],
                 "a core module exporting _start beside its downcall, through Sandbox#eval, must answer its " \
                 "invocation without running _start"
  end

  # A core module is wrapped before it is compiled, so its artifact is named
  # by the component it wrapped into rather than by the module's own bytes.
  # A fresh path misses the process's own cache, so the build reaches the disk.
  # @behavior RT-453
  def test_a_preview1_guests_artifact_is_named_by_the_component_it_wraps_into
    with_private_cache_root do |dir|
      wasm_path = File.join(dir, "key_probe.wat")
      FileUtils.cp(COMMAND_PATH, wasm_path)
      Kobako::Runtime.from_path(wasm_path, **runtime_options)
      own_bytes = Digest::SHA256.hexdigest(File.binread(wasm_path))

      assert_equal [1, false], [cached_artifacts(dir).size, cached_artifacts(dir).first.include?(own_bytes)],
                   "a core module built by Kobako::Runtime.from_path must cache one artifact, named by the " \
                   "component it wrapped into rather than by its own bytes"
    end
  end
end
