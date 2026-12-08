# frozen_string_literal: true

require "test_helper"

# E2E — a script waiting on its socket, through the real Guest Binary
# against a peer the test holds: before bytes come, once they come, once a
# read holds some back, and once the socket is closed.
class TestE2ENetworkSocketWait < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  WAITS = <<~RUBY
    socket = TCPSocket.new("127.0.0.1", %<port>d)
    before = [socket.wait_readable(0), socket.wait_writable(0).equal?(socket)]
    socket.write("\\r\\n")
    after = [socket.wait_readable.equal?(socket), socket.gets, socket.wait_readable(0)]
    socket.close
    closed = begin
      socket.wait_readable(0)
    rescue IOError => e
      e.message
    end
    [before, after, closed]
  RUBY

  # @behavior NW-132
  def test_a_script_waits_on_a_socket_as_crubys
    with_answering_peers("a\nb") do |port, mock|
      value = loopback_sandbox(port, network: mock).eval(format(WAITS, port: port)).value

      assert_equal [[nil, true], [true, "a\n", true], "closed stream"], value,
                   "TCPSocket#wait_readable(0) before bytes come must answer nil and #wait_writable(0) the " \
                   "socket; once bytes come #wait_readable must answer the socket, true while a #gets holds bytes " \
                   "back, and raise IOError once closed, as CRuby's do"
    end
  end

  CLOSING_FILENO = <<~RUBY
    socket = TCPSocket.new("127.0.0.1", %<port>d)
    $stdout.define_singleton_method(:fileno) { socket.close || 1 }
    begin
      IO.select([socket], [$stdout], nil, 0)
      :selected
    rescue IOError => e
      [e.class.to_s, e.message]
    end
  RUBY

  # @behavior NW-178
  def test_a_select_whose_fileno_closes_a_selected_socket_raises_io_error
    with_answering_peers("a") do |port, mock|
      value = loopback_sandbox(port, network: mock).eval(format(CLOSING_FILENO, port: port)).value

      assert_equal ["IOError", "closed stream"], value,
                   "IO.select of a TCPSocket beside an IO whose own #fileno closes that socket must raise " \
                   "IOError for the closed socket, not end the run"
    end
  end
end
