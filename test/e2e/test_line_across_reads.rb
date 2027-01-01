# frozen_string_literal: true

require "test_helper"
require "tempfile"

# E2E — lines whose separator, limit, or blank run stands where one read of a
# stream ends and the next begins. A file reads 4096 bytes at a time, and a
# socket answers first what the script put back. CRuby's own File, over the
# same text on the host, says what each line is.
class TestE2ELineAcrossReads < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  # The +gets+ arguments each text is read by, whose mark stands at the byte
  # named beside it.
  FILE_LINES = {
    ["\r\n", 4095] => ["\r\n"], ["abab", 4094] => ["bab"], ["aaab", 4094] => ["aab"],
    ["\n\n\n", 4095] => [""], ["\n", 4095] => ["\n", 4096], ["zz", 4095] => ["zz", 4096],
    ["end", 4096] => ["end"]
  }.freeze

  # @behavior FL-117
  def test_a_file_line_ends_where_its_separator_does_across_reads
    FILE_LINES.each do |(mark, at), args|
      text = "#{"x" * at}#{mark}rest#{mark}last"

      assert_equal crubys_lines(text, args), read_lines(text, args),
                   "File#readlines(#{args.map(&:inspect).join(", ")}) must answer CRuby's lines for a text " \
                   "holding #{mark.inspect} at byte #{at}, where one read of the file ends"
    end
  end

  # What each separator is read by, half put back and half still to come.
  SOCKET_LINES = {
    "\r\n" => %W[one\r \ntwo\r\n], "aab" => %w[xaa abyaab], "" => %W[one\n \n\ntwo\n\n]
  }.freeze

  READ_SOCKET = <<~RUBY
    socket = TCPSocket.new("127.0.0.1", %<port>d)
    socket.write("\\r\\n")
    socket.ungetbyte(%<prefix>p)
    socket.readlines(%<separator>p)
  RUBY

  # @behavior FL-117
  def test_a_socket_line_ends_where_its_separator_does_across_reads
    SOCKET_LINES.each do |separator, (prefix, response)|
      value = with_answering_peers(response) do |port, mock|
        loopback_sandbox(port, network: mock).eval(format(READ_SOCKET, port:, prefix:, separator:)).value
      end

      assert_equal crubys_lines(prefix + response, [separator]), value,
                   "readlines(#{separator.inspect}) of a socket must answer CRuby's lines where #{prefix.inspect} " \
                   "was put back before #{response.inspect} came"
    end
  end

  private

  def crubys_lines(text, args)
    Tempfile.create { |file| file.binmode.write(text) && file.rewind && file.readlines(*args) }
  end

  def read_lines(text, args)
    script = "File.open('/m/text') { |file| file.readlines(*#{args}) }"
    Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/m", Kobako::Filesystem::Tmpfs.new("text" => text))
                   .eval(script).value
  end
end
