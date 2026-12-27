# frozen_string_literal: true

require "test_helper"

# E2E — runs that read 16 MB or more and let go of each read. mruby collects by
# its count of objects, so a few large Strings would fill the memory long
# before it collects of its own. Each run has no +memory_limit+, so its peak
# tells what it would have needed.
class TestE2EMemoryOfReads < Minitest::Test
  include E2eGuestHelper
  include NetworkLoopback

  # The default +memory_limit+.
  BUDGET = 4 << 20

  # Each reads +file+ on from its start.
  FILE_READS = [
    "file.read", "file.read(262_144)", "file.pread(262_144, 0)", "file.gets(nil)",
    "file.readlines", "file.each_line { |line| line }"
  ].freeze

  # @behavior S-339
  def test_a_run_reads_more_of_a_file_than_its_memory_holds
    FILE_READS.each do |read|
      script = "file = File.open('/m/file'); 40.times { #{read}; file.rewind }"
      peak = file_sandbox.eval(script).usage.memory_peak

      assert_operator peak, :<, BUDGET,
                      "a run making #{read} 40 times of a 900 KB file, each let go of, must peak within 4 MiB"
    end
  end

  SOCKET_READS = [
    "socket.readpartial(65_536)", "socket.read(262_144)", "socket.gets", "socket.readline",
    "socket.recv(65_536)", "socket.sysread(65_536)"
  ].freeze

  # @behavior S-339
  def test_a_run_reads_more_of_a_socket_than_its_memory_holds
    SOCKET_READS.each do |read|
      peak = with_sending_server do |port|
        script = "socket = TCPSocket.new('127.0.0.1', #{port}); " \
                 "begin; loop { break unless #{read} }; rescue EOFError; end"
        loopback_sandbox(port, memory_limit: nil).eval(script).usage.memory_peak
      end

      assert_operator peak, :<, BUDGET,
                      "a run reading 16 MiB from a socket with #{read}, each let go of, must peak within 4 MiB"
    end
  end

  # @behavior S-339
  def test_a_run_reads_more_responses_than_its_memory_holds
    peak = with_repeating_http_server("x" * 300_000) do |port|
      script = "60.times { Net::HTTP.get('127.0.0.1', '/', #{port}) }"
      http_sandbox(port, memory_limit: nil, connection_limit: nil).eval(script).usage.memory_peak
    end

    assert_operator peak, :<, BUDGET,
                    "a run getting 60 responses of 300 KB with Net::HTTP.get, each let go of, must peak within 4 MiB"
  end

  private

  def file_sandbox
    lines = "#{"x" * 9_999}\n" * 90
    Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit: nil)
                   .mount("/m", Kobako::Filesystem::Tmpfs.new("file" => lines))
  end

  # A loopback server sending one connection 16 MiB in lines of 64 KiB.
  def with_sending_server
    server = TCPServer.new("127.0.0.1", 0)
    line = "#{"x" * 65_535}\n"
    thread = Thread.new { server.accept.then { |client| 256.times { client.write(line) } && client.close } }
    yield server.addr[1]
  ensure
    thread&.kill
    server&.close
  end

  # A loopback HTTP server answering each request with +body+.
  def with_repeating_http_server(body)
    server = TCPServer.new("127.0.0.1", 0)
    response = "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: #{body.bytesize}\r\n\r\n#{body}"
    thread = Thread.new { loop { answer_once(server.accept, response) } }
    yield server.addr[1]
  ensure
    thread&.kill
    server&.close
  end
end
