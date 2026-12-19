# frozen_string_literal: true

require "test_helper"

# E2E — a script's socket numbered from the table its files share, through
# the real Guest Binary against a peer the test holds.
class TestE2ENetworkSocketNumbers < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  NUMBERS = <<~RUBY
    file = File.open("/data/f", "w")
    tcp = TCPSocket.new("127.0.0.1", %<tcp>d)
    udp = UDPSocket.new
    numbers = [file, tcp, udp].map(&:fileno)
    wrapped = [tcp, udp].map { |socket| IO.new(socket.fileno).class.to_s }
    io = IO.new(tcp.fileno)
    io.write("ping")
    tcp.close_write
    answer = io.read
    io.close
    reused = File.open("/data/g", "w")
    taken = reused.fileno == numbers[1]
    tcp.close
    reused.write("kept")
    reused.close
    [numbers.uniq.size, wrapped, answer, taken, File.read("/data/g")]
  RUBY

  # @behavior NW-170
  def test_a_scripts_socket_numbers_from_the_table_its_files_share
    with_upcase_peer do |tcp, mock|
      sandbox = loopback_sandbox(tcp, network: mock).mount("/data", Kobako::Filesystem::Tmpfs.new, access: :read_write)
      value = sandbox.eval(format(NUMBERS, tcp: tcp)).value

      assert_equal [3, %w[IO IO], "PING", true, "kept"], value,
                   "a file's, a TCPSocket's, and a UDPSocket's #fileno must differ, IO.new must wrap each " \
                   "socket's number and carry its bytes, and a file taking a number an IO closed must stay " \
                   "open past the socket's close"
    end
  end
end
