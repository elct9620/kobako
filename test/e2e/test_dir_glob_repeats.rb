# frozen_string_literal: true

require "test_helper"

# E2E — a path several ways through one +Dir.glob+ pattern reach. Each literal
# is what CRuby 3.4 and 4.0 on Linux answer for the same tree.
class TestE2EDirGlobRepeats < Minitest::Test
  include E2eGuestHelper

  SCRIPT = <<~RUBY
    Dir.chdir("/t")
    ["**/*/**/*.rb", "**/{a,b}/**/*.rb", "**/*/**/"].map { |pattern| Dir.glob(pattern) }
  RUBY

  # @behavior FL-092
  def test_a_path_a_pattern_reaches_in_several_ways_is_answered_once
    files = %w[a/x.rb a/b/y.rb a/b/c/z.rb].to_h { |path| [path, "x"] }
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/t", Kobako::Filesystem::Tmpfs.new(files))
    rb = %w[a/b/c/z.rb a/b/y.rb a/x.rb]

    assert_equal [rb, rb, %w[a/ a/b/ a/b/c/]], sandbox.eval(SCRIPT).value,
                 "Dir.glob through the bundled guest must answer each path once where two **/ in a pattern " \
                 "reach it in several ways, as CRuby does"
  end
end
