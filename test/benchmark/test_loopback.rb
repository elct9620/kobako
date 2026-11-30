# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/v2/loopback"

# The rows that connect reach a stand-in server bound to this machine
# alone, which stops with the process that started it.
class KobakoBenchV2LoopbackTest < Minitest::Test
  LOOPBACK = Kobako::Bench::V2::Loopback

  def test_the_server_listens_on_the_loopback_address_alone
    server = LOOPBACK.new
    socket = Socket.tcp(server.address, server.port)

    assert_equal "127.0.0.1", server.address, "the stand-in server must listen on the loopback address and no other"
    assert_equal LOOPBACK::REPLY, socket.read, "a connection must read the server's fixed reply"
  ensure
    socket&.close
    server&.stop
  end

  def test_a_stopped_server_refuses_connections
    server = LOOPBACK.new
    server.stop

    assert_raises(Errno::ECONNREFUSED, "a stopped server must leave nothing listening on its port") do
      Socket.tcp(server.address, server.port)
    end
  end
end
