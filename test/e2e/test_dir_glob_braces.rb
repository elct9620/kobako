# frozen_string_literal: true

require "test_helper"

# E2E — the order and the paths a script's +Dir.glob+ answers for a pattern
# with braces, and for one read from a base. Each literal is what CRuby 3.4 on
# Linux answers for the same tree.
class TestE2EDirGlobBraces < Minitest::Test
  include E2eGuestHelper

  FILES = %w[a.rb ab b.txt lib/a.rb lib/deep/c.rb sub/a.rb sub/c.txt sub/deep/a.rb].freeze

  def globs(*calls)
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
                             .mount("/t", Kobako::Filesystem::Tmpfs.new(FILES.to_h { |path| [path, "x"] }))
    script = calls.map { |call| "Dir.glob(#{call})" }.join(", ")
    sandbox.eval(format('Dir.chdir("/t"); [%s]', script)).value
  end

  # @behavior FL-120
  def test_braces_under_a_recursive_segment_answer_each_path_once_in_walk_order
    assert_equal [%w[a.rb ab lib/a.rb lib/deep/c.rb sub/a.rb sub/deep/a.rb],
                  %w[a.rb b.txt lib/a.rb lib/deep/c.rb sub/a.rb sub/c.txt sub/deep/a.rb],
                  %w[lib/ sub/]],
                 globs('"**/{a*,*.rb}"', '"**/*.{rb,txt}"', '"**/{sub,lib}/"'),
                 "Dir.glob with braces beneath **/ must answer each path once, in the order the walk meets " \
                 "it, as CRuby does"
  end

  # @behavior FL-120
  def test_braces_past_a_wildcard_are_tried_in_order_in_each_directory
    assert_equal [%w[lib/a.rb sub/c.txt sub/a.rb], %w[sub/c.txt sub/a.rb], %w[sub/a.rb lib/a.rb],
                  %w[sub/deep/a.rb lib/a.rb]],
                 globs('"*/{*.txt,a.rb}"', '"sub/{*.txt,a.rb}"', '"{sub,lib}/a.rb"', '"**/{sub/deep,lib}/a.rb"'),
                 "Dir.glob with braces outside **/ must answer each alternative's paths in turn, in each " \
                 "directory a wildcard reached, as CRuby does"
  end

  # @behavior FL-121
  def test_braces_past_a_segment_under_a_recursive_one_answer_only_what_crubys_do
    assert_equal [[], [], %w[sub/deep/a.rb], %w[lib/a.rb sub/a.rb sub/c.txt]],
                 globs('"**/*/{a,c}.rb"', '"**/sub/{deep/a,a}.rb"', '"**/*/{deep/a,a}.rb"', '"**/{sub,lib}/{a,c}.*"'),
                 "Dir.glob with braces past a segment beneath **/ must answer the paths CRuby answers and no " \
                 "other, though the pattern names more"
  end

  # @behavior FL-122
  def test_a_pattern_naming_its_base_answers_the_base
    assert_equal [%w[/ lib/ lib/deep/ sub/ sub/deep/], [""], [], %w[a.rb lib/a.rb sub/a.rb sub/deep/a.rb]],
                 globs('"**/", base: "/t"', '"", base: "/t"', '""', '"**//a.rb"'),
                 "Dir.glob with base: must answer the base itself as \"/\" for **/ and as \"\" for an empty " \
                 "pattern, and join each name with one separator, as CRuby does"
  end

  # Each deeper than a walk calling itself for every level fits on the guest's
  # stack.
  DEEP = <<~RUBY
    Dir.chdir("/t")
    [Dir.glob("a/" * 2_000), Dir.glob("{" * 5_000 + "d" + "}" * 5_000)]
  RUBY

  # @behavior FL-133
  def test_a_glob_takes_a_pattern_of_any_depth
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
                             .mount("/t", Kobako::Filesystem::Tmpfs.new("d/note" => "x"))

    assert_equal [[], %w[d]], sandbox.eval(DEEP).value,
                 "Dir.glob must answer no path for a pattern naming 2,000 directories that are missing, and the " \
                 "directory 5,000 nested braces spell, as CRuby does"
  end
end
