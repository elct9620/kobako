# frozen_string_literal: true

require "test_helper"
require "support/opens_note"

# E2E — a file whose read or write failed, where a stream of WASI 0.2 ends for
# good, through the real Guest Binary's File.
class TestE2EFileStreamFailures < Minitest::Test
  include E2eGuestHelper

  def run_script(filesystem, script)
    Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/data", filesystem, access: :read_write).eval(script).value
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

  READS_AFTER_A_REFUSED_APPEND = <<~RUBY
    File.write("/data/note", "hello")
    file = File.open("/data/note", "a+")
    file.read(1)
    refused = begin
      file.write("y" * 100_000)
    rescue Errno::ENOSPC => e
      e.class.to_s
    end
    [refused, file.pos, file.read]
  RUBY

  # @behavior FL-115
  def test_a_file_whose_append_failed_reads_on_from_where_it_stood
    assert_equal ["Errno::ENOSPC", 1, "ello"],
                 run_script(Kobako::Filesystem::Tmpfs.new(size: 64 * 1024), READS_AFTER_A_REFUSED_APPEND),
                 "IO#write of more than a Tmpfs has room for, to a File opened \"a+\" and read one byte into, must " \
                 "raise Errno::ENOSPC and leave IO#pos at 1, so the next read answers the rest, as CRuby's does"
  end

  # A file whose read numbered +at+ fails with +error+.
  class FailsOnRead
    class << self
      attr_accessor :error, :at
    end

    def initialize(note)
      @note = note
      @reads = 0
    end

    def size = @note.bytesize

    def pread(length, offset)
      raise self.class.error if (@reads += 1) == self.class.at

      @note.byteslice(offset, length)
    end
  end

  # What +script+ answers over a file of +note+ whose read numbered +at+ fails
  # with +error+.
  def read_past(error, script, at: 1, note: "hello")
    FailsOnRead.error = error
    FailsOnRead.at = at
    run_script(OpensNote.new(FailsOnRead, note:), script)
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
    assert_equal ["Errno::EIO", "hello", ""], read_past(Errno::EIO, READS_AFTER_A_FAILURE),
                 "IO#read must raise Errno::EIO as the Filesystem's file does, and the same File's next read must " \
                 "answer what the file holds, not an end it never reached"
  end

  READS_AFTER_A_FAILED_EOF = <<~RUBY
    file = File.open("/data/note.txt")
    failed = begin
      file.eof?
    rescue Errno::EIO => e
      e.class.to_s
    end
    [failed, file.eof?, file.read]
  RUBY

  # @behavior FL-115
  def test_a_file_whose_eof_failed_reads_on
    assert_equal ["Errno::EIO", false, "hello"], read_past(Errno::EIO, READS_AFTER_A_FAILED_EOF),
                 "IO#eof? must raise Errno::EIO as the Filesystem's file does, and the same File's next read must " \
                 "answer what the file holds, not an end it never reached"
  end

  # A file longer than one read of it, so a read may fail after another.
  LONG_NOTE = ("hello" * 50_000).freeze

  WHOLE_READS = [
    'File.read("/data/note.txt").bytesize',
    'File.open("/data/note.txt") { |f| f.read(250_000).bytesize }',
    'File.open("/data/note.txt") { |f| f.gets.bytesize }'
  ].freeze

  # @behavior FL-116
  def test_a_read_interrupted_is_made_again
    WHOLE_READS.product([1, 2]).each do |script, at|
      assert_equal LONG_NOTE.bytesize, read_past(Errno::EINTR, script, at:, note: LONG_NOTE),
                   "#{script} must answer all 250000 bytes though read #{at} of the Filesystem's file raises " \
                   "Errno::EINTR"
    end
  end

  # @behavior FL-116
  def test_a_read_refused_as_a_broken_pipe_raises
    script = 'begin; File.read("/data/note.txt").bytesize; rescue Errno::EPIPE => e; e.class.to_s; end'
    [1, 2].each do |at|
      assert_equal "Errno::EPIPE", read_past(Errno::EPIPE, script, at:, note: LONG_NOTE),
                   "File.read must raise Errno::EPIPE as read #{at} of the Filesystem's file does, not answer what " \
                   "came before it"
    end
  end
end
