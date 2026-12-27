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

  # @behavior IO-086
  def test_a_call_that_moves_nothing_asks_how_the_stream_was_opened
    expected = (["not opened for reading"] * 2) + (["not opened for writing"] * 4) + [0, ""]

    assert_equal expected, sandbox.eval(NOTHING_MOVED).value,
                 "a read of 0, a gets of 0, and a write of nothing through Sandbox#eval must raise IOError on a " \
                 "stream not opened for them, and a write of one empty String must answer 0, as CRuby's do"
  end
end
