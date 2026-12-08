# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/loopback"

# The rows that connect reach a stand-in server bound to this machine
# alone, which stops with the process that started it.
class KobakoBenchLoopbackTest < Minitest::Test
  LOOPBACK = Kobako::Bench::Loopback

  def test_the_server_listens_on_the_loopback_address_alone
    server = LOOPBACK.new
    socket = Socket.tcp(server.address, server.port)

    assert_equal "127.0.0.1", server.address, "the stand-in server must listen on the loopback address and no other"
    assert_equal LOOPBACK::REPLY, socket.read, "a connection must read the server's fixed reply"
  ensure
    socket&.close
    server&.stop
  end

  # A killed process holds no socket, so nothing it listened on stays open.
  def test_a_stopped_server_ends_its_process
    assert_predicate LOOPBACK.new.stop, :signaled?,
                     "a stopped server must end its process, so nothing listens on its port after"
  end
end
