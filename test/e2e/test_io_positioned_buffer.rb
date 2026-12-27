# frozen_string_literal: true

require "test_helper"

# E2E — a script reading at an offset into a String it gives. Each literal is
# what CRuby 3.4 answers for the same calls.
class TestE2EIOPositionedBuffer < Minitest::Test
  include E2eGuestHelper

  INTO_A_BUFFER = <<~RUBY
    buffer = +"stale text"
    answer = File.open("/m/f") { |file| file.pread(2, 1, buffer) }
    [answer, answer.equal?(buffer)]
  RUBY

  # @behavior FL-075
  def test_a_positioned_read_fills_a_buffer_it_is_given
    assert_equal ["el", true], sandbox("hello").eval(INTO_A_BUFFER).value,
                 "IO#pread of 2 bytes from offset 1 into a String through the bundled guest must answer " \
                 "that String, holding only what it read"
  end

  # @behavior FL-065
  def test_a_positioned_read_at_the_end_empties_the_buffer_it_is_given
    script = <<~RUBY
      File.open("/m/f") do |file|
        [3, 0].map { |length| into = "stale"; [(file.pread(length, 10, into) rescue :eof), into] }
      end
    RUBY
    assert_equal [[:eof, ""], %w[stale stale]], sandbox("hello").eval(script).value,
                 "IO#pread past the end into a String through the bundled guest must raise and empty it, " \
                 "and one of 0 bytes must answer it unchanged"
  end

  INTO_ANY_BUFFER = <<~RUBY
    File.open("/m/f") do |file|
      into = lambda do |buffer, offset|
        file.pread(900_000, offset, buffer).bytesize
      rescue StandardError => e
        e.class.to_s
      end
      [into.call(+"", 0), into.call("y" * 700_000, 0), into.call("full".freeze, 0), into.call("full".freeze, 900_000)]
    end
  RUBY

  # @behavior FL-118
  def test_a_positioned_read_takes_any_buffer_the_read_fits
    assert_equal [900_000, 900_000, "FrozenError", "FrozenError"], sandbox("x" * 900_000).eval(INTO_ANY_BUFFER).value,
                 "IO#pread of a 900 KB file must fill an empty String and one of 700 KB, and must raise " \
                 "FrozenError for a frozen one, at the file's end too"
  end

  private

  def sandbox(content)
    Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/m", Kobako::Filesystem::Tmpfs.new("f" => content))
  end
end
