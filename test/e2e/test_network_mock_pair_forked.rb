# frozen_string_literal: true

require "test_helper"

# E2E — a Mock's pair in a process that forked after making it: the pair is
# the parent's, so the child's guest is refused at the paired address and the
# parent's guest alone reaches the test's end.
class TestE2ENetworkMockPairForked < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  # The child prints what its guest's connect raised, and the parent what
  # its test end read once its own guest wrote and closed.
  SCRIPT = <<~RUBY
    require "kobako"
    mock = Kobako::Network::Mock.new
    mock.resolve("paired.test", to: "93.184.216.34")
    peer = mock.pair("93.184.216.34", 80)
    connect = <<~GUEST
      begin
        socket = TCPSocket.new("paired.test", 80)
        socket.write(%p)
        socket.close
        :connected
      rescue => e
        e.class.to_s
      end
    GUEST
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), network: mock).network(:web) do |net|
      net.endpoint "paired.test", port: 80, protocol: :tcp
    end
    pid = fork do
      print sandbox.eval(format(connect, "child")).value, " "
      $stdout.flush
      exit!(0)
    end
    Process.wait(pid)
    sandbox.eval(format(connect, "parent"))
    print peer.read
  RUBY

  def setup
    super
    require_fork
  end

  # @behavior NW-271
  def test_a_forked_child_holds_no_pair_its_parent_made
    assert_equal "Errno::ECONNREFUSED parent", run_ruby(SCRIPT),
                 "a guest in a child forked after a Mock's pair was made must be refused at the paired " \
                 "address, and the test's end must read the parent's guest alone"
  end
end
