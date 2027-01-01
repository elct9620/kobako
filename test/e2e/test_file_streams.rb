# frozen_string_literal: true

require "test_helper"
require "support/opens_note"

# E2E — a file a script goes on reading or writing where a stream of WASI 0.2
# would have ended, through the real Guest Binary's File: past an end that
# moved, and across a long append.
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

  # @behavior FL-128
  def test_a_file_read_whole_past_the_memory_limit_is_the_memory_limits_refusal
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit: 2 << 20)
                             .mount("/data", Kobako::Filesystem::Tmpfs.new("big" => "x" * (8 << 20)))
    rescue_script = 'begin; File.read("/data/big"); rescue NoMemoryError => e; e.class.to_s; end'

    assert_equal "NoMemoryError", sandbox.eval(rescue_script).value,
                 "File.read of 8 MiB under a 2 MiB memory_limit must raise NoMemoryError in the guest"
    assert_raises(Kobako::MemoryLimitError, "File.read of 8 MiB under a 2 MiB memory_limit must end the run so") do
      sandbox.eval('File.read("/data/big")')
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

  APPENDS_IN_TURN = <<~RUBY
    mine = File.open("/data/log", "a+")
    theirs = File.open("/data/log", "a")
    mine.write("mine\\n")
    theirs.write("theirs\\n")
    answers = [mine.gets, mine.pos]
    mine.write("again\\n")
    mine.truncate(2)
    answers << mine.pos
  RUBY

  # @behavior FL-123
  def test_an_append_leaves_the_position_where_it_landed
    on_each_filesystem do |filesystem|
      assert_equal ["theirs\n", 12, 18], run_script(filesystem, APPENDS_IN_TURN),
                   "IO#gets and IO#pos on a file opened \"a+\" must go on from the end of its own IO#write, over " \
                   "#{filesystem.class}, whatever another File appended or File#truncate cut since, as CRuby's do"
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

  # @behavior FL-126
  def test_a_file_opened_as_text_reads_its_bytes_as_they_are
    script = 'File.write("/data/crlf", "a\r\nb\r\n"); File.open("/data/crlf", "rt") { |f| f.read }'

    assert_equal "a\r\nb\r\n", run_script(Kobako::Filesystem::Tmpfs.new, script),
                 "IO#read of a file opened rt through Sandbox#eval must keep each \\r, where CRuby drops it"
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
end
