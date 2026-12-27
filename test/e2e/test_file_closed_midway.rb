# frozen_string_literal: true

require "test_helper"

# E2E — a stream closed by what a call on it converts or yields to, with
# another file opened right after, which takes the lowest descriptor free. A
# call going on with the number it read first would reach that other file.
class TestE2EFileClosedMidway < Minitest::Test
  include E2eGuestHelper

  CLOSES_AS_IT_CONVERTS = <<~RUBY
    class Closes
      def initialize(io) = @io = io
      def to_s = close("TAKEN")
      def to_int = close(3)

      private

      def close(answer)
        @io.close
        $other = File.open("/data/other", "r+")
        answer
      end
    end

    File.write("/data/note", "note\\n")
    File.write("/data/other", "other\\n")
    calls = { write: [], pwrite: [0], read: [], pread: [0] }
    outcomes = calls.map do |name, rest|
      io = File.open("/data/note", "r+")
      io.__send__(name, Closes.new(io), *rest)
    rescue IOError => e
      e.message
    end
    [outcomes, File.read("/data/note"), File.read("/data/other")]
  RUBY

  CLOSES_AS_IT_YIELDS = <<~RUBY
    File.write("/data/note", "note 1\\nnote 2\\n")
    File.write("/data/other", "other 1\\nother 2\\n")
    lines = []
    io = File.open("/data/note")
    begin
      io.each_line do |line|
        lines << line
        io.close
        $other = File.open("/data/other")
      end
    rescue IOError => e
      lines << e.message
    end
    lines
  RUBY

  # @behavior FL-119
  def test_a_stream_its_argument_closes_reaches_no_other_file
    assert_equal [["closed stream"] * 4, "note\n", "other\n"], run_script(CLOSES_AS_IT_CONVERTS),
                 "IO#write, #pwrite, #read, and #pread whose argument closes the stream as it converts must raise " \
                 "IOError and leave the file opened since alone, as CRuby's do"
  end

  # @behavior FL-119
  def test_a_stream_its_block_closes_reads_no_other_file
    assert_equal ["note 1\n", "closed stream"], run_script(CLOSES_AS_IT_YIELDS),
                 "IO#each_line whose block closes the stream must raise IOError and yield no line of the file " \
                 "opened since, as CRuby's does"
  end

  private

  def run_script(script)
    Kobako::Sandbox.new(wasm_path: REAL_WASM)
                   .mount("/data", Kobako::Filesystem::Tmpfs.new, access: :read_write).eval(script).value
  end
end
