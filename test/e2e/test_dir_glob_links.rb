# frozen_string_literal: true

require "test_helper"

# E2E — how a script's +Dir.glob+ meets the links and the paths it cannot
# reach beneath a Bind. Each literal is what CRuby 4.0 on Linux answers for
# the same tree.
class TestE2EDirGlobLinks < Minitest::Test
  include E2eGuestHelper

  # @behavior FL-094
  def test_a_pattern_walk_follows_a_link_only_where_a_wildcard_names_it
    TestPaths.host_directory do |host|
      assert_equal [%w[sub/deep/e.rb], %w[link/ sub/], %w[link/deep/e.rb sub/deep/e.rb]],
                   link_sandbox(host)
                     .eval('Dir.chdir("/t"); ["**/e.rb", "*/", "*/**/e.rb"].map { |p| Dir.glob(p) }').value,
                   "Dir.glob through the bundled guest must leave a linked directory to **/ and descend " \
                   "through it where a wildcard names it, as CRuby does"
    end
  end

  UNREACHED_SCRIPT = <<~RUBY
    attempt = ->(call) { begin; call.call; rescue SystemCallError => e; e.class.to_s; end }
    Dir.chdir("/t")
    long = "x" * 300
    ["loop/", "loop/**/", "loop/*", long + "/", long + "/**/", long + "/*",
     "{sub,loop}/**/", "{sub," + long + "}/**/"].map { |pattern| attempt.call(-> { Dir.glob(pattern) }) } +
      [Dir.glob("**/", base: "loop"), Dir.glob("**/", base: long)]
  RUBY

  UNREACHED_ANSWERS = [
    [], [], "Errno::ELOOP", [], [], "Errno::ENAMETOOLONG", %w[sub/ sub/deep/], %w[sub/ sub/deep/], [], []
  ].freeze

  # @behavior FL-132
  def test_a_pattern_asking_for_directories_passes_over_a_path_it_cannot_reach
    TestPaths.host_directory do |host|
      sandbox = link_sandbox(host)
      File.symlink("loop", File.join(host, "loop"))

      assert_equal UNREACHED_ANSWERS, sandbox.eval(UNREACHED_SCRIPT).value,
                   "Dir.glob with a pattern ending in / or **/ must answer nothing for a link to itself or an " \
                   "overlong name, and raise only where a wildcard lists it, as CRuby does"
    end
  end

  private

  # A Sandbox binding +host+ at /t, holding +sub/deep/e.rb+ and +link+ to +sub+.
  def link_sandbox(host)
    FileUtils.mkdir_p(File.join(host, "sub", "deep"))
    File.write(File.join(host, "sub", "deep", "e.rb"), "x")
    File.symlink("sub", File.join(host, "link"))
    Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/t", Kobako::Filesystem::Bind.new(host))
  end
end
