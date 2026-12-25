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

  # Answers a body of ARGV[1] bytes under a content-length of ARGV[0]. It
  # closes only once a part of the request's body waits unread, as a close with
  # nothing unread ends the connection instead of resetting it, and once the
  # client's host acknowledged the whole answer, as the reset drops the rest.
  SERVER = <<~'RUBY'
    require "socket"

    SO_NWRITE = 0x1024 # macOS <sys/socket.h>
    SIOCOUTQ = 0x5411 # Linux <linux/sockios.h>

    def unacknowledged(client)
      return client.getsockopt(:SOCKET, SO_NWRITE).int if RUBY_PLATFORM.include?("darwin")

      left = [0].pack("i")
      client.ioctl(SIOCOUTQ, left)
      left.unpack1("i")
    end

    says, sends = ARGV.map { |size| Integer(size) }
    server = TCPServer.new("127.0.0.1", 0)
    $stdout.puts(server.addr[1])
    $stdout.flush
    loop do
      client = server.accept
      head = +""
      head << client.recv(1) until head.end_with?("\r\n\r\n")
      client.recv(1, Socket::MSG_PEEK)
      client.write("HTTP/1.1 200 OK\r\ncontent-length: #{says}\r\n\r\n#{"y" * sends}")
      sleep 0.001 until unacknowledged(client).zero?
      client.close
    end
  RUBY

  SCRIPT = <<~RUBY.freeze
    body = "x" * 1_000_000
    (1..#{POSTS}).to_a.map do
      Net::HTTP.new("127.0.0.1", %<port>d).post("/", body).body.size
    rescue IOError, SystemCallError => e
      e.class.to_s
    end
  RUBY

  # A body no buffer of kobako's own holds whole stays on the host's side of
  # the connection as the reset arrives.
  # @behavior NW-298
  def test_a_response_is_read_though_its_server_closed_with_the_body_unread
    [2, 100_000].each do |size|
      assert_equal({ size => POSTS }, answers_of_refusing_server(size, size),
                   "Net::HTTP#post of a megabyte to a server that answers #{size} bytes and closes without " \
                   "reading the body must answer that response every time, as CRuby's does")
    end
  end

  # @behavior NW-299
  def test_a_response_a_reset_cuts_short_raises_rather_than_answering_what_arrived
    assert_equal({ "Errno::ECONNRESET" => POSTS }, answers_of_refusing_server(10, 2),
                 "Net::HTTP#post to a server that resets the connection inside its response's body must raise " \
                 "Errno::ECONNRESET every time, as CRuby's does")
  end

  private

  # How often each answer came of POSTS posts to a server that says its
  # response holds +says+ bytes and sends +sends+.
  def answers_of_refusing_server(says, sends)
    skip "Windows discards what arrived once the peer resets" if Gem.win_platform?

    with_refusing_server(says, sends) do |port|
      http_sandbox(port, timeout: 30, memory_limit: 16 << 20).eval(format(SCRIPT, port:)).value.tally
    end
  end

  def with_refusing_server(*sizes)
    reader, writer = IO.pipe
    pid = Process.spawn(RbConfig.ruby, "-e", SERVER, *sizes.map(&:to_s), out: writer)
    writer.close
    yield Integer(reader.gets)
  ensure
    Process.kill(:KILL, pid)
    Process.wait(pid)
    reader.close
  end
end
