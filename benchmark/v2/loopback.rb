# frozen_string_literal: true

require "rbconfig"
require "socket"

module Kobako
  module Bench
    module V2
      # A stand-in server on this machine alone, for the rows that connect:
      # it listens on the loopback address only, answers every connection
      # with REPLY, and closes it. It runs in a process of its own, so the
      # instructions it retires never reach a worker's counts, and it stops
      # when the process that started it exits.
      class Loopback
        ADDRESS = "127.0.0.1"
        REPLY = "ok\n"
        SERVE = <<~RUBY.freeze
          require "socket"
          server = TCPServer.new(#{ADDRESS.inspect}, 0)
          $stdout.puts(server.local_address.ip_address, server.local_address.ip_port)
          $stdout.flush
          loop do
            client = server.accept
            client.write(#{REPLY.inspect})
            client.close
          end
        RUBY

        attr_reader :address, :port

        # The server this process started, starting it on first use.
        def self.shared
          @shared ||= new.tap { |server| at_exit { server.stop } }
        end

        def initialize
          @reader, writer = IO.pipe
          @pid = Process.spawn(RbConfig.ruby, "-e", SERVE, out: writer)
          writer.close
          @address = @reader.gets.chomp
          @port = Integer(@reader.gets)
        end

        # KILL, as Windows terminates a process on no other signal; the
        # server keeps nothing that needs closing.
        def stop
          Process.kill(:KILL, @pid)
          Process.wait(@pid)
          @reader.close
        end
      end
    end
  end
end
