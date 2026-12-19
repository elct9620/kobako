# frozen_string_literal: true

require "test_helper"

# E2E — a Filesystem a Host App writes in Ruby, mounted like the kinds
# kobako ships and reached through the real Guest Binary's File.
class TestE2ERubyFilesystem < Minitest::Test
  include E2eGuestHelper

  # WASI 0.2 drops a file with no result, so only a preview1 build's close
  # can carry a refusal back to the script.
  CLOSE_REFUSED = GuestBuild.wasip2? ? "closed" : "refused"
  CLOSE_REFUSAL_REACHES = GuestBuild.wasip2? ? "close in the script all the same" : "raise it in the script"

  # Files held in a Hash, flat beneath the root. It answers no change
  # method, so it takes writes to its files but nothing else.
  class KeepsFilesInHash
    attr_reader :files

    def initialize(files)
      @files = files.transform_values(&:b)
    end

    def open(path, flags)
      raise Errno::ENOENT, path unless @files.key?(path) || flags.anybits?(File::CREAT)

      @files[path] = "".b if !@files.key?(path) || flags.anybits?(File::TRUNC)
      ServesHashEntry.new(@files, path)
    end

    def stat(path)
      return FilesystemStat.new(directory: true, size: 0, ino: 1) if path.empty?

      size = @files.fetch(path) { raise Errno::ENOENT, path }.bytesize
      FilesystemStat.new(directory: false, size: size, ino: @files.keys.index(path) + 2)
    end
  end

  # One file of a +KeepsFilesInHash+, answering the IO subset a file needs.
  class ServesHashEntry
    def initialize(files, path)
      @files = files
      @path = path
    end

    def pread(length, offset) = @files.fetch(@path).byteslice(offset, length)

    def pwrite(data, offset)
      content = @files.fetch(@path).ljust(offset, "\0")
      @files[@path] = content.byteslice(0, offset) + data.b + (content.byteslice((offset + data.bytesize)..) || "".b)
      data.bytesize
    end

    def size = @files.fetch(@path).bytesize
  end

  def read_note(filesystem, script = 'File.read("/data/note.txt")', access: :read)
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    yield sandbox if block_given?
    sandbox.mount("/data", filesystem, access: access).eval(script).value
  end

  def raising_on_open(error)
    Class.new(KeepsFilesInHash) { define_method(:open) { |*| raise error } }.new("note.txt" => "hello")
  end

  # @behavior RF-001
  def test_a_ruby_object_answering_open_and_stat_mounts_as_a_filesystem
    assert_equal "hello", read_note(KeepsFilesInHash.new("note.txt" => "hello")),
                 "a file a Ruby Filesystem holds read through Sandbox#mount must read back its content"
  end

  # @behavior RF-002
  def test_a_script_writes_through_a_ruby_filesystem
    filesystem = KeepsFilesInHash.new({})
    read_note(filesystem, 'File.write("/data/new.txt", "made"); nil', access: :read_write)

    assert_equal "made", filesystem.files["new.txt"],
                 "a file written through a read-write Sandbox#mount of a Ruby Filesystem must land in the object"
  end

  # @behavior RF-003
  def test_a_change_a_ruby_filesystem_does_not_answer_is_refused_as_read_only
    script = 'begin; File.delete("/data/note.txt"); rescue Errno::EROFS; "refused"; end'

    assert_equal "refused", read_note(KeepsFilesInHash.new("note.txt" => "hello"), script, access: :read_write),
                 "File.delete through a Ruby Filesystem with no unlink must raise Errno::EROFS"
  end

  # @behavior RF-004
  def test_an_errno_a_ruby_filesystem_raises_reaches_the_script
    script = 'begin; File.read("/data/note.txt"); rescue Errno::EACCES; "denied"; end'

    assert_equal "denied", read_note(raising_on_open(Errno::EACCES), script),
                 "an open whose Ruby Filesystem raises Errno::EACCES must raise Errno::EACCES in the script"
  end

  # @behavior RF-005
  def test_any_other_error_a_ruby_filesystem_raises_reaches_the_script_as_eio
    script = 'begin; File.read("/data/note.txt"); rescue Errno::EIO; "failed"; end'

    assert_equal "failed", read_note(raising_on_open(RuntimeError), script),
                 "an open whose Ruby Filesystem raises a RuntimeError must raise Errno::EIO in the script"
  end

  # ENOTSUP is also what a file lacking +close+ answers inside the host, so
  # only its reaching the script tells a refusal from a file with no close.
  # @behavior RF-006 RF-020
  def test_a_close_a_ruby_filesystems_file_refuses_still_closes_the_scripts_file
    %w[EACCES ENOTSUP].each do |errno|
      refusing = Class.new(ServesHashEntry) { define_method(:close) { raise Errno.const_get(errno) } }
      filesystem = KeepsFilesInHash.new("note.txt" => "hello")
      filesystem.define_singleton_method(:open) { |path, _flags| refusing.new(files, path) }
      script = %(f = File.open("/data/note.txt"); begin; f.close; "closed"; rescue Errno::#{errno}; "refused"; end)

      assert_equal CLOSE_REFUSED, read_note(filesystem, script),
                   "File#close whose Ruby file raises Errno::#{errno} must #{CLOSE_REFUSAL_REACHES}"
    end
  end

  # A store taking a file whole at its close refuses it there, as a write
  # landing before the close cannot tell.
  # @behavior RF-047
  def test_a_close_a_ruby_file_refuses_still_lets_a_whole_file_read_or_write_answer
    refusing = Class.new(ServesHashEntry) { define_method(:close) { raise Errno::EACCES } }
    ['File.read("/data/note.txt")', 'File.write("/data/note.txt", "x")'].each do |call|
      filesystem = KeepsFilesInHash.new("note.txt" => "hello")
      filesystem.define_singleton_method(:open) { |path, _flags| refusing.new(files, path) }
      script = %(begin; #{call}; "answered"; rescue Errno::EACCES; "refused"; end)

      assert_equal GuestBuild.wasip2? ? "answered" : "refused", read_note(filesystem, script, access: :read_write),
                   "#{call} through a Ruby Filesystem whose file's close raises Errno::EACCES must " \
                   "#{CLOSE_REFUSAL_REACHES}"
    end
  end

  # The file object is referred to from the guest's descriptor alone, so
  # only its registration keeps a collection at every allocation from
  # freeing it between two reads.
  # @behavior RF-007
  def test_a_file_the_script_holds_open_outlives_the_hosts_garbage_collection
    script = 'f = File.open("/data/note.txt"); a = f.read(2); Host::Churn.call; a + f.read(3)'
    GC.stress = true
    read = read_note(KeepsFilesInHash.new("note.txt" => "hello"), script) do |sandbox|
      sandbox.bind("Host::Churn", -> { Array.new(20) { |i| "s#{i}" }.size })
    end

    assert_equal "hello", read, "a file held open through a Ruby Filesystem must read on after every collection"
  ensure
    GC.stress = false
  end

  # The arguments and keywords a Ruby Filesystem's +rename+ is told as the
  # script renames a file beneath a mount with a block.
  def told_on_rename
    told = []
    filesystem = KeepsFilesInHash.new("a" => "x")
    filesystem.define_singleton_method(:rename) do |*args, **kwargs|
      told << [args, kwargs]
      files[args[1]] = files.delete(args[0])
    end
    Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/data", filesystem, access: :read_write) { true }
                   .eval('File.rename("/data/a", "/data/b")')
    told
  end

  # The runtime refuses what may not move before the object is asked, so
  # a block's mount tells the object no more than File.rename does.
  # @behavior RF-010
  def test_a_ruby_filesystems_rename_is_told_the_two_paths_alone
    assert_equal [[%w[a b], {}]], told_on_rename,
                 "a Ruby Filesystem's rename through File.rename beneath a Sandbox#mount with a block must " \
                 "be told the old and new paths alone"
  end

  def overlay_of_a_ruby_filesystem
    Kobako::Filesystem::Overlay.new(lower: [KeepsFilesInHash.new("note.txt" => "hello")],
                                    upper: Kobako::Filesystem::Tmpfs.new)
  end

  # The Overlay is the only thing referring to its Ruby Layer, so only its
  # marking keeps a full collection from freeing it.
  # @behavior RF-008
  def test_a_ruby_filesystem_lives_as_long_as_the_overlay_holding_it_as_a_layer
    overlay = overlay_of_a_ruby_filesystem
    3.times { GC.start(full_mark: true, immediate_sweep: true) }

    assert_equal "hello", read_note(overlay),
                 "a Ruby Filesystem held only as a Layer of an Overlay must still answer after a full collection"
  end
end
