# frozen_string_literal: true

require "test_helper"
require "support/opens_note"

# E2E — a file a script goes on reading or writing where a stream of WASI 0.2
# would have ended, through the real Guest Binary's File: past an end that
# moved, across a long append, and after a call that failed.
class TestE2EFileStreams < Minitest::Test
  include E2eGuestHelper

  def run_script(filesystem, script)
    Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/data", filesystem, access: :read_write).eval(script).value
  end

  # Runs the block on each built-in Filesystem a script writes.
  def on_each_filesystem
    yield Kobako::Filesystem::Tmpfs.new
    TestPaths.host_directory { |dir| yield Kobako::Filesystem::Bind.new(dir) }
  end

  GROWS_UNDER_A_READER = <<~RUBY
    writer = File.open("/data/log", "w")
    reader = File.open("/data/log")
    Array.new(3) do |at|
      writer.write("line \#{at}\\n")
      [reader.gets, reader.gets, reader.read]
    end
  RUBY

  # @behavior FL-113
  def test_a_file_that_grew_reads_on_past_the_end_met_before
    on_each_filesystem do |filesystem|
      assert_equal Array.new(3) { |at| ["line #{at}\n", nil, ""] }, run_script(filesystem, GROWS_UNDER_A_READER),
                   "IO#gets on a file read to its end must answer each line another File wrote since, and then nil, " \
                   "over #{filesystem.class}, as CRuby's does"
    end
  end

  GROWS_BY_ITS_OWN_HAND = <<~RUBY
    File.write("/data/note", "ab")
    file = File.open("/data/note", "r+")
    read = [file.read]
    file.truncate(1)
    read << file.read
    file.truncate(4)
    read << file.read
  RUBY

  # @behavior FL-113
  def test_a_file_cut_and_grown_again_reads_from_its_position
    on_each_filesystem do |filesystem|
      assert_equal ["ab", "", "\0\0"], run_script(filesystem, GROWS_BY_ITS_OWN_HAND),
                   "IO#read past the end of a file cut short must answer \"\", and what stands past its position " \
                   "once File#truncate lengthened it, over #{filesystem.class}, as CRuby's does"
    end
  end

  # A file keeping how long each append it was handed is.
  class CountsAppends
    class << self
      attr_accessor :lengths
    end

    def initialize(note) = @note = note
    def pread(length, offset) = @note.byteslice(offset, length)
    def size = @note.bytesize
    def pwrite(data, _offset) = data.bytesize

    def append(data)
      self.class.lengths << data.bytesize
      @note << data
      @note.bytesize
    end
  end

  # @behavior FL-114
  def test_a_long_string_is_appended_in_one_write
    CountsAppends.lengths = []
    run_script(OpensNote.new(CountsAppends),
               'File.open("/data/note.txt", "a") { |f| f.write("x" * 1_000_000); f.write("y" * 150_000) }')

    assert_equal [1_000_000, 150_000], CountsAppends.lengths,
                 "IO#write of one String to a file opened to append must hand the Filesystem one append of all of " \
                 "it, so no other writer's lands inside, as Linux's write does"
  end

  WRITES_AFTER_A_FULL_TMPFS = <<~RUBY
    File.write("/data/filler", "x" * 60_000)
    file = File.open("/data/note", "w")
    refused = begin
      file.write("y" * 20_000)
    rescue Errno::ENOSPC => e
      e.class.to_s
    end
    File.delete("/data/filler")
    [refused, file.write("ok"), file.write("ok"), file.close, File.read("/data/note")]
  RUBY

  # @behavior FL-115
  def test_a_file_whose_write_failed_takes_the_next_write
    assert_equal ["Errno::ENOSPC", 2, 2, nil, "okok"],
                 run_script(Kobako::Filesystem::Tmpfs.new(size: 64 * 1024), WRITES_AFTER_A_FULL_TMPFS),
                 "IO#write must raise Errno::ENOSPC on a full Tmpfs, and the same File must take its next writes " \
                 "once room is made, as CRuby's does"
  end

  # A file whose first read fails.
  class FailsOneRead
    def initialize(note)
      @note = note
      @failed = false
    end

    def size = @note.bytesize

    def pread(length, offset)
      return @note.byteslice(offset, length) if @failed

      @failed = true
      raise Errno::EIO
    end
  end

  READS_AFTER_A_FAILURE = <<~RUBY
    file = File.open("/data/note.txt")
    failed = begin
      file.read
    rescue Errno::EIO => e
      e.class.to_s
    end
    [failed, file.gets, file.read]
  RUBY

  # @behavior FL-115
  def test_a_file_whose_read_failed_reads_again
    assert_equal ["Errno::EIO", "hello", ""], run_script(OpensNote.new(FailsOneRead), READS_AFTER_A_FAILURE),
                 "IO#read must raise Errno::EIO as the Filesystem's file does, and the same File's next read must " \
                 "answer what the file holds, not an end it never reached"
  end
end
