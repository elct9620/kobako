# frozen_string_literal: true

require "test_helper"

# E2E — what a script may name a path by, and the permission it opens one
# with. Each literal is what CRuby 3.4 on Linux answers, but for a report's
# mode, which no guest file has.
class TestE2EFilePathConversion < Minitest::Test
  include E2eGuestHelper

  PATH_CONVERSIONS = <<~RUBY
    by_path = Object.new
    def by_path.to_path; "/m/f"; end
    by_str = Object.new
    def by_str.to_str; "/m/f"; end
    by_both = Object.new
    def by_both.to_path; "/m/f"; end
    def by_both.to_str; "/m/none"; end
    [by_path, by_str, by_both].map { |path| File.read(path) } + [Dir.children(Dir.new("/m/d"))]
  RUBY

  EMPTY = <<~RUBY
    Dir.chdir("/m")
    attempt = ->(call) { begin; call.call; rescue Exception => e; e.class.to_s; end }
    [-> { File.open("") }, -> { File.read("") }, -> { File.stat("") }, -> { Dir.children("") },
     -> { Dir.chdir("") }, -> { Dir.mkdir("") }, -> { File.exist?("") }, -> { File.directory?("") },
     -> { Dir.exist?("") }].map(&attempt) + [Dir.pwd]
  RUBY

  # @behavior FL-103
  def test_a_path_call_refuses_an_empty_path_as_linux_does
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/m", Kobako::Filesystem::Tmpfs.new("f" => "x"))

    assert_equal (["Errno::ENOENT"] * 6) + [false, false, false, "/m"], sandbox.eval(EMPTY).value,
                 "an empty path through the bundled guest must raise Errno::ENOENT from each call that " \
                 "raises and answer false from each predicate, never naming the working directory"
  end

  PERMISSIONS = <<~RUBY
    opened = [["/m/a", 0o600], ["/m/b", nil], ["/m/c", "0600"]].map do |path, permission|
      File.open(path, "w", permission) { :opened }
    rescue TypeError => e
      e.class.to_s
    end
    opened + [Dir.children("/m").sort, File.stat("/m/a").respond_to?(:mode)]
  RUBY

  # @behavior FL-124
  def test_an_open_takes_a_permission_and_keeps_none
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
                             .mount("/m", Kobako::Filesystem::Tmpfs.new, access: :read_write)

    assert_equal [:opened, :opened, "TypeError", %w[a b], false], sandbox.eval(PERMISSIONS).value,
                 "File.open through the bundled guest must take an Integer or nil permission and keep none, " \
                 "and must raise TypeError for a String, making no file"
  end

  JOINS = <<~RUBY
    deep = ["core"]; 20_000.times { deep = [deep] }
    own = []; own << own
    [File.join("a", deep), begin; File.join(own); rescue ArgumentError => e; e.message; end]
  RUBY

  # @behavior FL-127
  def test_a_path_joins_an_array_nested_to_any_depth
    assert_equal ["a/core", "recursive array"], Kobako::Sandbox.new(wasm_path: REAL_WASM).eval(JOINS).value,
                 "File.join through Sandbox#eval must join what an Array 20,000 deep holds, and raise " \
                 "ArgumentError for an Array that holds itself, as CRuby does"
  end

  # @behavior FL-101
  def test_a_path_call_takes_what_answers_to_path_or_to_str
    filesystem = Kobako::Filesystem::Tmpfs.new("f" => "hello", "d/x" => "1")
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/m", filesystem)

    assert_equal ["hello", "hello", "hello", %w[x]], sandbox.eval(PATH_CONVERSIONS).value,
                 "File.read and Dir.children through the bundled guest must take an object answering " \
                 "to_path or to_str, to_path before to_str, as CRuby does"
  end
end
