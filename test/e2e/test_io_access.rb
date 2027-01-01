# frozen_string_literal: true

require "test_helper"

# E2E — a script calling a stream the way it was not opened for, through
# real mruby, held to CRuby's: a call that moves nothing asks too.
class TestE2EIoAccess < Minitest::Test
  include E2eGuestHelper
  include WritableNote

  NOTHING_MOVED = <<~RUBY
    writer = File.open("/data/out.txt", "w")
    reader = File.open("/data/note.txt")
    [-> { writer.read(0) }, -> { writer.gets(0) }, -> { reader.write }, -> { reader.write("", "") },
     -> { $stdin.write }, -> { $stdin.write("a") }, -> { reader.write("") }, -> { reader.read(0) }].map do |call|
      call.call
    rescue IOError => e
      e.message
    end
  RUBY

  # Each write through an IO held to "r", then each read through one held to
  # "w", both over one file opened "r+", and what the file holds at the end.
  WRAP_SCRIPT = <<~RUBY
    file = File.open("/data/note.txt", "r+")
    reader = IO.new(file.fileno, "r")
    writer = IO.new(file.fileno, "w")
    [-> { reader.write("Z") }, -> { reader.puts("Z") }, -> { reader.pwrite("Z", 0) },
     -> { reader.wait_writable(0) }, -> { reader.dup.write("Z") },
     -> { writer.read }, -> { writer.gets }, -> { writer.eof? }, -> { writer.pread(1, 0) },
     -> { writer.wait_readable(0) }, -> { writer.dup.read }, -> { file.read }].map do |call|
      call.call
    rescue IOError => e
      e.message
    end
  RUBY

  NEGATIVE_OFFSETS = <<~RUBY
    writer = File.open("/data/out.txt", "w")
    reader = File.open("/data/note.txt")
    [-> { reader.pwrite("a", -1) }, -> { writer.pread(1, -1) },
     -> { writer.pwrite("a", -1) }, -> { reader.pread(1, -1) }].map do |call|
      call.call
    rescue IOError, SystemCallError => e
      e.class.to_s
    end
  RUBY

  CLOSED_WRITES = <<~RUBY
    file = File.open("/data/out.txt", "w")
    file.close
    [-> { file.write("") }, -> { (file << "").equal?(file) }, -> { file.print("") }, -> { file.printf("") },
     -> { file.write("", "") }].map do |call|
      call.call
    rescue IOError => e
      e.message
    end
  RUBY

  # @behavior IO-086
  def test_a_call_that_moves_nothing_asks_how_the_stream_was_opened
    expected = (["not opened for reading"] * 2) + (["not opened for writing"] * 4) + [0, ""]

    assert_equal expected, sandbox.eval(NOTHING_MOVED).value,
                 "a read of 0, a gets of 0, and a write of nothing through Sandbox#eval must raise IOError on a " \
                 "stream not opened for them, and a write of one empty String must answer 0, as CRuby's do"
  end

  # @behavior IO-093
  def test_a_write_of_one_empty_string_asks_nothing_of_a_closed_stream
    assert_equal [0, true, nil, nil, "closed stream"], sandbox.eval(CLOSED_WRITES).value,
                 "write, <<, print and printf of one empty String must answer on a closed file, and a write " \
                 "of two must raise IOError"
  end

  # @behavior FL-129
  def test_an_io_wrapped_with_a_mode_is_held_to_it
    expected = (["not opened for writing"] * 5) + (["not opened for reading"] * 6) + [""]

    assert_equal expected, sandbox.eval(WRAP_SCRIPT).value,
                 "each write through IO.new(fd, \"r\") and each read through IO.new(fd, \"w\") must raise " \
                 "IOError though the file was opened r+, and leave the file empty"
  end

  # @behavior FL-130
  def test_how_a_stream_was_opened_is_asked_before_the_offset
    assert_equal %w[IOError IOError Errno::EINVAL Errno::EINVAL], sandbox.eval(NEGATIVE_OFFSETS).value,
                 "pwrite and pread at a negative offset must raise IOError on a file not opened for them, " \
                 "and Errno::EINVAL on one that is"
  end
end
