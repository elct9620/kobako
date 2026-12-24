# frozen_string_literal: true

require "test_helper"
require "rbconfig"

# E2E — a script's Net::HTTP whose server answers, then closes with the
# request's body unread, so the host resets the connection under the write.
# The server runs in a process of its own, as this one's GVL would keep its
# close from falling between the guest's read and its write.
class TestE2ENetworkHttpRefusedBody < Minitest::Test
  include E2eGuestHelper
  include NetworkSandboxes

  # Which of the response and the failed write comes first is the host's to
  # settle, so the script posts often enough to meet both.
  POSTS = 40

  SERVER = <<~'RUBY'
    require "socket"
    server = TCPServer.new("127.0.0.1", 0)
    $stdout.puts(server.addr[1])
    $stdout.flush
    loop do
      client = server.accept
      nil until client.gets.to_s.chomp.empty?
      client.write("HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
      client.close
    end
  RUBY

  SCRIPT = <<~RUBY.freeze
    body = "x" * 1_000_000
    (1..#{POSTS}).to_a.map do
      Net::HTTP.new("127.0.0.1", %<port>d).post("/", body).body
    rescue IOError, SystemCallError => e
      e.class.to_s
    end
  RUBY

  # @behavior NW-298
  def test_a_response_is_read_though_its_server_closed_with_the_body_unread
    skip "Windows discards what arrived once the peer resets" if Gem.win_platform?

    answers = with_refusing_server { |port| http_sandbox(port, timeout: 30).eval(format(SCRIPT, port:)).value }

    assert_equal({ "ok" => POSTS }, answers.tally,
                 "Net::HTTP#post of a megabyte to a server that answers and closes without reading the body " \
                 "must answer that response every time, as CRuby's does")
  end

  private

  def with_refusing_server
    reader, writer = IO.pipe
    pid = Process.spawn(RbConfig.ruby, "-e", SERVER, out: writer)
    writer.close
    yield Integer(reader.gets)
  ensure
    Process.kill(:KILL, pid)
    Process.wait(pid)
    reader.close
  end
end
