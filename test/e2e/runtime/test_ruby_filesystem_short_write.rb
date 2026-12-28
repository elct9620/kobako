# frozen_string_literal: true

require "test_helper"

# E2E — a write to a file written in Ruby that takes it a part at a time stops
# between the parts once the run is past its timeout, so how much a guest
# writes at once holds the run no longer than the one call.
class TestE2ERubyFilesystemShortWrite < Minitest::Test
  include E2eGuestHelper

  # Room for the guest to reach its first write.
  TIMEOUT = 0.2

  # Takes one byte of each write, the first taking as long as the run's
  # timeout from its own call, past the timeout that began before it.
  class TakesAByte
    attr_reader :writes

    def initialize
      @writes = 0
    end

    def pread(_length, _offset) = ""
    def size = 0

    def pwrite(_data, _offset)
      @writes += 1
      sleep TIMEOUT if @writes == 1
      1
    end
  end

  # The one file +note+ at its root.
  HoldsNote = Struct.new(:note) do
    def open(_path, _flags) = note
    def children(_path) = %w[note]

    def stat(path)
      FilesystemStat.new(directory: path.empty?, size: 0, ino: path.empty? ? 1 : 2)
    end
  end

  # @behavior RT-476
  def test_a_write_past_its_timeout_hands_over_no_further_part
    note = TakesAByte.new
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, timeout: TIMEOUT)
                             .mount("/", HoldsNote.new(note), access: :read_write)

    assert_raises(Kobako::TimeoutError, "a guest write past its timeout must raise Kobako::TimeoutError") do
      sandbox.eval('File.open("/note", "r+") { |file| file.write("x" * 8) }')
    end
    assert_equal 1, note.writes,
                 "a guest write of 8 bytes to a Ruby file taking one at a time, whose first pwrite outlasts the " \
                 "timeout, must hand over no further part"
  end
end
