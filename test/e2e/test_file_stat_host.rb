# frozen_string_literal: true

require "test_helper"
require "socket"

# E2E — what +File::Stat+ reads of the links and special files a Bind's host
# holds. Each literal is what CRuby 3.4 on Linux answers, unless a comment says
# why not.
class TestE2EFileStatHost < Minitest::Test
  include E2eGuestHelper

  LINKS = <<~RUBY
    link = File.lstat("/d/l")
    through = File.stat("/d/l")
    [[link.ftype, link.symlink?, link.file?], [through.ftype, through.symlink?, through.file?, through.size],
     File.ftype("/d/l"), File.lstat("/d/dangling").symlink?,
     [File.symlink?("/d/l"), File.symlink?("/d/f"), File.symlink?("/d/none"), File.symlink?("/d/dangling")]]
  RUBY

  SPECIAL = <<~RUBY
    null = File.stat("/dev/null")
    socket = File.stat("/d/sock")
    pipe = File.stat("/d/pipe")
    [null.chardev?, null.ftype, socket.socket?, socket.ftype, pipe.ftype, Dir.chdir("/d") { File.lstat("pipe").ftype },
     pipe.respond_to?(:pipe?) && pipe.pipe?]
  RUBY

  BENEATH_A_BLOCK = <<~RUBY
    opened = begin
      File.open("/d/secret")
    rescue Errno::EACCES => e
      e.class.to_s
    end
    [File.stat("/d/secret").size, File.lstat("/d/secret").size, File.size?("/d/secret"), opened]
  RUBY

  def bind_sandbox(host, &block)
    Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/d", Kobako::Filesystem::Bind.new(host), &block)
  end

  def link_sandbox(host)
    File.write(File.join(host, "f"), "hello")
    File.symlink("f", File.join(host, "l"))
    File.symlink("missing", File.join(host, "dangling"))
    bind_sandbox(host)
  end

  # @behavior FL-039
  def test_a_stat_follows_a_link_and_an_lstat_reports_it
    answer = TestPaths.host_directory { |host| link_sandbox(host).eval(LINKS).value }

    assert_equal [["link", true, false], ["file", false, true, 5], "link", true, [true, false, false, true]], answer,
                 "File.lstat, File.ftype, and File.symlink? through a Bind must read a link as itself, and File.stat " \
                 "must read what it points at"
  end

  # @behavior FL-048
  def test_a_special_file_reads_as_itself
    skip "this host has no FIFOs, socket files, or /dev/null" if Gem.win_platform?
    answer = TestPaths.host_directory do |host|
      File.mkfifo(File.join(host, "pipe"))
      UNIXServer.open(File.join(host, "sock")) do
        bind_sandbox(host).mount("/dev", Kobako::Filesystem::Bind.new("/dev")).eval(SPECIAL).value
      end
    end

    assert_equal [true, "characterSpecial", true, "socket", "fifo", "fifo", true], answer,
                 "File.stat, and File.lstat of a relative path inside Dir.chdir, through a Bind must read a device, " \
                 "a socket, and a FIFO as themselves"
  end

  BLOCK_DEVICE = <<~RUBY
    stat = File.stat(%<path>p)
    [stat.ftype, stat.blockdev?, stat.chardev?]
  RUBY

  # @behavior FL-111
  def test_a_block_device_reads_as_itself
    device = Dir["/dev/*"].find { |path| File.blockdev?(path) }
    skip "this host has no block device" unless device
    stat = Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/dev", Kobako::Filesystem::Bind.new("/dev"))
                          .eval(format(BLOCK_DEVICE, path: device))

    assert_equal ["blockSpecial", true, false], stat.value,
                 "File.stat through a Bind of #{device}, a block device, must read it as a block device"
  end

  # A block decides each open and each change, and leaves a stat alone, so a
  # report shows no more of a refused path than +File.size+ already does.
  # @behavior FL-049
  def test_a_block_leaves_a_stat_alone_and_still_refuses_the_open
    answer = TestPaths.host_directory do |host|
      File.write(File.join(host, "secret"), "x")
      bind_sandbox(host) { |path, _access| path != "/d/secret" }.eval(BENEATH_A_BLOCK).value
    end

    assert_equal [1, 1, 1, "Errno::EACCES"], answer,
                 "File.stat and File.lstat beneath a Sandbox#mount block refusing the path must still report it, and " \
                 "File.open of it must raise Errno::EACCES"
  end
end
