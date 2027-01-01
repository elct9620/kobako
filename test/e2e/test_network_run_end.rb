# frozen_string_literal: true

require "test_helper"

# E2E — a run that ends while bytes its script wrote still wait for a peer
# that has read none of them, through the real guest binary: the peer reads
# them after the run, as it does once a Linux process exits.
class TestE2ENetworkRunEnd < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs
  include ChildProcess

  WRITES_UNTIL_FULL = <<~RUBY
    socket = TCPSocket.new("127.0.0.1", %<port>d)
    sent = 0
    loop do
      n = socket.write_nonblock("x" * 10_000, exception: false)
      break if n == :wait_writable
      sent += n
    end
    %<ending>s
    sent
  RUBY

  # The peer sends to a connection its run left sending, which resets it; the
  # child lives on until the peer read that. macOS may drop a reset meeting a
  # full window, and answers one to whatever comes next, so a peer reading
  # nothing sends again. A stream that ended whole had left for the host before
  # the peer sent, so it was no longer sending, and another takes its place.
  FORKS_WHILE_SENDING = <<~RUBY.freeze
    require "kobako"
    mock = Kobako::Network::Mock.new
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), network: mock).egress(:web) do |net|
      net.endpoint "127.0.0.1", port: 8080, protocol: :tcp, addresses: [:local]
    end
    ending = nil
    until ending
      peer = mock.pair("127.0.0.1", 8080)
      unread = sandbox.eval(#{format(WRITES_UNTIL_FULL, port: 8080, ending: "socket.close").dump}).value
      alive, done = IO.pipe
      pid = fork do
        done.close
        alive.read
        exit!(0)
      end
      begin
        loop do
          begin
            peer.write("late")
          rescue Errno::EPIPE
            # The reset came first, and the read below answers it.
          end
          unread -= peer.readpartial(65_536).bytesize while peer.wait_readable(0.1)
        end
      rescue EOFError => e
        ending = e.class if unread.positive?
      rescue SystemCallError => e
        ending = e.class
      end
      done.close
      Process.wait(pid)
      peer.close
    end
    print ending
  RUBY

  # @behavior NW-164
  def test_a_peer_reading_after_the_run_reads_every_byte_a_socket_wrote
    { "closed" => "socket.close", "left open" => "" }.each do |left, ending|
      size, peer = run_writing_until_full(ending)

      assert_equal size, peer.read.bytesize,
                   "a run ending with a TCPSocket #{left} must leave a peer that starts reading only then " \
                   "every byte TCPSocket#write_nonblock took"
    ensure
      peer&.close
    end
  end

  # @behavior NW-306
  def test_a_forked_child_keeps_no_connection_its_parent_still_sends_on
    require_fork

    assert_equal "Errno::ECONNRESET", run_ruby(FORKS_WHILE_SENDING),
                 "a peer sending to a socket whose run ended must read the reset while a child forked " \
                 "since then still runs"
  end

  private

  # How many bytes a run's socket took before it ended as +ending+ does, and
  # the peer, which has read none of them.
  def run_writing_until_full(ending)
    mock = Kobako::Network::Mock.new
    peer = mock.pair(ADDRESS, PORT)
    script = format(WRITES_UNTIL_FULL, port: PORT, ending:)
    [loopback_sandbox(PORT, network: mock).eval(script).value, peer]
  end
end
