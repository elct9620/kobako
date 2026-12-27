# frozen_string_literal: true

require "test_helper"

require "fileutils"

# Where the compiled-artifact disk cache goes by the environment. A relative
# root would follow the working directory, into one a guest may hold as a
# Mount.
class TestRuntimeArtifactCacheRoot < Minitest::Test
  include GuestGuard
  include RuntimeOptions
  include PrivateCacheRoot

  FIXTURE_PATH = TestPaths.fixture("minimal_abi_ok.wat")
  HOME_VARIABLE = Gem.win_platform? ? "LOCALAPPDATA" : "HOME"

  def setup = require_fixture(FIXTURE_PATH)

  # @behavior RT-472
  def test_a_relative_cache_root_is_not_used
    with_private_cache_root do |dir|
      home = File.join(dir, "home")
      build_in(dir, "first.wat", "XDG_CACHE_HOME" => "relative", HOME_VARIABLE => home)
      build_in(dir, "second.wat", "XDG_CACHE_HOME" => "relative", HOME_VARIABLE => "relative_home")

      assert_equal [1, 1], [artifacts_under(home), artifacts_under(dir)],
                   "a relative XDG_CACHE_HOME must leave the artifact to the platform's cache folder, and a " \
                   "relative home beside it must leave it uncached"
    end
  end

  private

  def artifacts_under(dir) = Dir.glob("#{dir}/**/*.cwasm", File::FNM_DOTMATCH).size

  # Build a runtime over a copy of the fixture named +name+, with +dir+ as the
  # working directory and +variables+ in the environment.
  def build_in(dir, name, variables)
    wasm_path = File.join(dir, name)
    FileUtils.cp(FIXTURE_PATH, wasm_path)
    originals = variables.to_h { |variable, _| [variable, ENV.fetch(variable, nil)] }
    ENV.update(variables)
    Dir.chdir(dir) { Kobako::Runtime.from_path(wasm_path, **runtime_options) }
  ensure
    ENV.update(originals)
  end
end
