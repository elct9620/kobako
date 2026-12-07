# frozen_string_literal: true

require "test_helper"

# E2E — how often a guest's path reaches a Filesystem written in Ruby,
# through the real Guest Binary's File.
class TestE2ERubyFilesystemWalk < Minitest::Test
  include E2eGuestHelper

  # One file three directories deep, recording each path its `stat` is
  # asked about.
  class HoldsDeepFile
    DIRECTORIES = ["", "a", "a/b", "a/b/c"].freeze

    attr_reader :asked

    def initialize
      @asked = []
    end

    def open(path, _flags)
      raise Errno::ENOENT, path unless path == "a/b/c/note.txt"

      StringIO.new(+"deep")
    end

    def stat(path)
      @asked << path
      depth = DIRECTORIES.index(path)
      return FilesystemStat.new(directory: true, size: 7, ino: depth + 1) if depth
      raise Errno::ENOENT, path unless path == "a/b/c/note.txt"

      FilesystemStat.new(directory: false, size: 4, ino: DIRECTORIES.size + 1)
    end
  end

  # A walk reads what kind each name is, as Linux's reads the dentry, so the
  # read itself asks the object nothing more.
  # @behavior RF-022
  def test_a_path_through_directories_asks_stat_about_each_name
    filesystem = HoldsDeepFile.new
    Kobako::Sandbox.new(wasm_path: REAL_WASM)
                   .mount("/data", filesystem, access: :read)
                   .eval('File.read("/data/a/b/c/note.txt")')

    assert_equal ["a", "a/b", "a/b/c", "a/b/c/note.txt", "a/b/c/note.txt"], filesystem.asked,
                 "a file three directories deep read through Sandbox#mount of a Ruby Filesystem must ask its stat " \
                 "once about each name on the way, and again about the file once open"
  end

  # The same deep file, vouching that only the guest changes it.
  class ClaimsExclusive < HoldsDeepFile
    def exclusive? = true
  end

  # @behavior RF-040
  def test_an_exclusive_filesystem_is_asked_about_a_directory_once
    filesystem = ClaimsExclusive.new
    Kobako::Sandbox.new(wasm_path: REAL_WASM)
                   .mount("/data", filesystem, access: :read)
                   .eval('2.times { File.read("/data/a/b/c/note.txt") }')

    assert_equal [1, 1, 1], %w[a a/b a/b/c].map { |name| filesystem.asked.count(name) },
                 "a file three directories deep read twice through Sandbox#mount of a Ruby Filesystem whose " \
                 "exclusive? answers true must ask its stat about each directory once"
  end

  # Directories and files held by path, vouching that only the guest changes
  # them.
  class MakesDirectoriesExclusively
    attr_reader :entries

    def initialize
      @entries = { "" => true }
    end

    def exclusive? = true

    def stat(path)
      directory = @entries.fetch(path) { raise Errno::ENOENT, path }
      FilesystemStat.new(directory: directory, size: 0, ino: @entries.keys.index(path) + 1)
    end

    def open(path, _flags)
      @entries[path] = false
      TakesWrites.new
    end

    def mkdir(path) = @entries[path] = true
  end

  # A file of +MakesDirectoriesExclusively+, taking each write whole.
  class TakesWrites
    def pwrite(data, _offset) = data.bytesize
    def size = 0
  end

  # @behavior RF-046
  def test_an_exclusive_filesystem_reaches_a_directory_the_script_made
    filesystem = MakesDirectoriesExclusively.new
    made = Kobako::Sandbox.new(wasm_path: REAL_WASM)
                          .mount("/data", filesystem, access: :read_write)
                          .eval('Dir.mkdir("/data/d"); File.write("/data/d/note.txt", "x"); File.directory?("/data/d")')

    assert_equal [true, false], [made.value, filesystem.entries["d/note.txt"]],
                 "a directory made through Sandbox#mount of a Ruby Filesystem whose exclusive? answers true " \
                 "must stand for File.directory?, and take the file File.write makes in it"
  end

  # The same deep file, unable to say whether only the guest changes it.
  class FailsExclusive < HoldsDeepFile
    def exclusive? = raise(IOError, "cannot tell")
  end

  # @behavior RF-041
  def test_what_exclusive_raises_reaches_the_mount
    err = assert_raises(IOError) do
      Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/data", FailsExclusive.new, access: :read)
    end

    assert_equal "cannot tell", err.message,
                 "Sandbox#mount of a Ruby Filesystem whose exclusive? raises IOError must raise that " \
                 "IOError rather than mount it as not exclusive"
  end

  # @behavior RF-026
  def test_a_directory_reports_the_size_its_stat_answers
    size = Kobako::Sandbox.new(wasm_path: REAL_WASM)
                          .mount("/data", HoldsDeepFile.new, access: :read)
                          .eval('File.size("/data/a/b")').value

    assert_equal 7, size,
                 "File.size of a directory a Ruby Filesystem holds, mounted by Sandbox#mount, must answer the " \
                 "size its stat answers"
  end

  # A file whose +size+ differs from what its filesystem's +stat+ answers, so
  # a script tells which of them answered.
  class SizesApart
    # One open file, answering a size of its own.
    AnswersItsSize = Data.define(:bytes) do
      def size = bytes.bytesize
      def pread(length, offset) = bytes.byteslice(offset, length) || ""
    end

    def initialize
      @names = { "f" => AnswersItsSize.new("hello") }
    end

    def open(path, _flags) = @names.fetch(path) { raise Errno::ENOENT, path }

    def stat(path)
      return FilesystemStat.new(true, 0, 1) if path.empty?
      raise Errno::ENOENT, path unless @names.key?(path)

      FilesystemStat.new(false, 105, 2)
    end

    def unlink(path) = @names.delete(path)
  end

  SIZES_APART = <<~RUBY
    file = File.open("/data/f")
    sizes = [file.size, File.size("/data/f")]
    File.unlink("/data/f")
    sizes << file.size
  RUBY

  # Only a walk taking a dentry of its own past the file open on the old one
  # keeps the path asking +stat+, and only the file kept on that old dentry
  # answers once the name is gone.
  # @behavior RF-027
  def test_an_open_file_keeps_its_answers_apart_from_its_paths
    sizes = Kobako::Sandbox.new(wasm_path: REAL_WASM)
                           .mount("/data", SizesApart.new, access: :read_write)
                           .eval(SIZES_APART).value

    assert_equal [5, 105, 5], sizes,
                 "File#size and File.size through Sandbox#mount of a Ruby Filesystem must answer the open " \
                 "file's size and the path's stat, and File#size must still answer once the name is removed"
  end

  # A directory that becomes a file under the same inode number once a file in
  # it opens, while still answering for the name beneath it.
  class ChangesKind
    def open(_path, _flags)
      @replaced = true
      StringIO.new(+"held")
    end

    def stat(path)
      case path
      when "" then FilesystemStat.new(true, 0, 1)
      when "dir" then FilesystemStat.new(!@replaced, 0, 2)
      when "dir/inner" then FilesystemStat.new(false, 4, 3)
      else raise Errno::ENOENT, path
      end
    end
  end

  # The open file keeps the dentry of +dir+ alive past the change, and +stat+
  # still answers beneath it, so only comparing the kind stops the walk there.
  # @behavior RF-035
  def test_a_name_whose_kind_changed_is_found_afresh
    exists = Kobako::Sandbox.new(wasm_path: REAL_WASM)
                            .mount("/data", ChangesKind.new, access: :read)
                            .eval('held = File.open("/data/dir/inner"); [File.exist?("/data/dir/inner"), held.read]')
                            .value

    assert_equal [false, "held"], exists,
                 "File.exist? through Sandbox#mount of a Ruby Filesystem whose directory's stat now answers a file " \
                 "under the same ino must not walk through it, while a file already open still reads"
  end
end
