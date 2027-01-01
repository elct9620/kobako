# frozen_string_literal: true

require "test_helper"

# E2E — the root every Sandbox#mount is reached from, through the real guest
# binary: the guest walks from `/` as Linux walks from a process's root, and
# where the host app mounts nothing there, the root holds only the way to
# each mount.
class TestE2EMountRoot < Minitest::Test
  include E2eGuestHelper

  # @behavior MT-060
  def test_the_root_holds_only_the_way_to_each_mount
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
                             .mount("/data", Kobako::Filesystem::Tmpfs.new)
                             .mount("/opt/app", Kobako::Filesystem::Tmpfs.new)
    script = '[Dir.children("/").sort, Dir.children("/opt"), ' \
             'begin; File.write("/x", "1"); :wrote; rescue Errno::EROFS; :erofs; end]'

    assert_equal [%w[data opt], %w[app], :erofs], sandbox.eval(script).value,
                 "with no Sandbox#mount at /, Dir.children must list only the way to each mount and a write raise EROFS"
  end

  # @behavior MT-061
  def test_a_dotdot_out_of_a_mount_at_the_root_climbs_into_the_root
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
                             .mount("/data", Kobako::Filesystem::Tmpfs.new)
                             .mount("/tmp", Kobako::Filesystem::Tmpfs.new("y" => "tmp-y"))
    script = '[File.read("/data/../tmp/y"), (Dir.chdir("/data"); File.read("../tmp/y"))]'

    assert_equal %w[tmp-y tmp-y], sandbox.eval(script).value,
                 "File.read through a `..` out of one Sandbox#mount must reach a sibling mount, as Linux's does"
  end

  # @behavior MT-068
  def test_a_dotdot_at_the_root_stays_at_the_root
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
                             .mount("/data", Kobako::Filesystem::Tmpfs.new("y" => "data-y"))
    script = '[File.read("/../data/y"), File.read("/data/../../data/y"), ' \
             '(Dir.chdir("/"); File.read("../data/y"))]'

    assert_equal %w[data-y data-y data-y], sandbox.eval(script).value,
                 "File.read through a `..` at the root must stay at the root, as Linux's does"
  end

  THROUGH_LINKS = <<~RUBY
    attempt = ->(&call) { begin; call.call; rescue SystemCallError => e; e.class.to_s; end }
    [attempt.call { File.read("/a/open") }, attempt.call { File.read("/a/secret") },
     attempt.call { File.write("/a/ro", "w") }, attempt.call { File.read("/a/host") }]
  RUBY

  # Each link names an absolute path, which the guest resolves from its own
  # root, so it reaches only what that path reaches there.
  # @behavior MT-069
  def test_a_link_reaches_only_what_its_targets_path_reaches
    answer = TestPaths.host_directory do |link_dir|
      TestPaths.host_directory { |target_dir| through_links(link_dir, target_dir) }
    end

    assert_equal ["open", "Errno::EACCES", "Errno::EROFS", "Errno::ENOENT"], answer,
                 "File.read and File.write through an absolute link in a Sandbox#mount must answer as the link's " \
                 "target path does in the guest: the block refuses, a read-only mount raises EROFS, and a host " \
                 "path is not found"
  end

  # @behavior MT-062
  def test_a_mount_at_the_root_is_the_root
    root = Kobako::Filesystem::Tmpfs.new("data/.keep" => "", "etc/.keep" => "")
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
                             .mount("/", root, access: :read_write)
                             .mount("/data", Kobako::Filesystem::Tmpfs.new)
    script = 'list = Dir.children("/").sort; File.write("/x", "1"); list'

    assert_equal [%w[data etc], "1"], [sandbox.eval(script).value, sandbox.eval('File.read("/x")').value],
                 "a Sandbox#mount at / must be the root the guest lists and writes"
  end

  private

  # What THROUGH_LINKS answers with +link_dir+ at +/a+, holding a link to each
  # target, and +target_dir+ at +/b+ behind a block refusing its +secret+.
  def through_links(link_dir, target_dir)
    %w[open secret].each { |name| File.write(File.join(target_dir, name), name) }
    { "open" => "/b/open", "secret" => "/b/secret", "ro" => "/ro/f", "host" => File.join(target_dir, "open") }
      .each { |name, target| File.symlink(target, File.join(link_dir, name)) }
    linked_sandbox(link_dir, target_dir).eval(THROUGH_LINKS).value
  end

  def linked_sandbox(link_dir, target_dir)
    Kobako::Sandbox.new(wasm_path: REAL_WASM)
                   .mount("/a", Kobako::Filesystem::Bind.new(link_dir), access: :read_write)
                   .mount("/b", Kobako::Filesystem::Bind.new(target_dir)) { |path, _access| path != "/b/secret" }
                   .mount("/ro", Kobako::Filesystem::Tmpfs.new("f" => "ro"))
  end
end
