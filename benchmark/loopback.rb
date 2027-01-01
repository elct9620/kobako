# frozen_string_literal: true

require "rbconfig"
require "socket"

module Kobako
  module Bench
    # A stand-in server on this machine alone, for the rows that connect:
    # it listens on the loopback address only and answers as its kind says.
    # It runs in a process of its own, so the instructions it retires never
    # reach a worker's counts, and it stops when the process that started
    # it exits.
    #
    # [+:reply+] answers every TCP connection with REPLY, and closes it.
    # [+:echo+] reads a message's size as the first line of a TCP
    #   connection, then sends back each message of that size once it has
    #   read it whole, until the client closes.
    # [+:http+] answers every HTTP request with REPLY as its body, and
    #   closes the connection.
    # [+:udp+] sends every datagram back to its sender.
    class Loopback
      ADDRESS = "127.0.0.1"
      REPLY = "ok\n"
      RESPONSE = "HTTP/1.1 200 OK\r\ncontent-length: #{REPLY.bytesize}\r\nconnection: close\r\n\r\n#{REPLY}".freeze
      ANNOUNCE = <<~RUBY
        require "socket"
        announce = lambda do |server|
          $stdout.puts(server.local_address.ip_address, server.local_address.ip_port)
          $stdout.flush
        end
      RUBY
      SERVES = {
        reply: <<~RUBY,
          server = TCPServer.new(#{ADDRESS.inspect}, 0)
          announce.call(server)
          loop do
            client = server.accept
            client.write(#{REPLY.inspect})
            client.close
          end
        RUBY
        echo: <<~RUBY,
          server = TCPServer.new(#{ADDRESS.inspect}, 0)
          announce.call(server)
          loop do
            Thread.new(server.accept) do |client|
              size = Integer(client.gets)
              while (message = client.read(size)) && message.bytesize == size
                client.write(message)
              end
            rescue IOError, SystemCallError, ArgumentError, TypeError
              nil
            ensure
              client.close
            end
          end
        RUBY
        http: <<~RUBY,
          server = TCPServer.new(#{ADDRESS.inspect}, 0)
          announce.call(server)
          loop do
            Thread.new(server.accept) do |client|
              nil until client.gets.to_s.chomp.empty?
              client.write(#{RESPONSE.inspect})
            rescue IOError, SystemCallError
              nil
            ensure
              client.close
            end
          end
        RUBY
        udp: <<~RUBY
          server = UDPSocket.new
          server.bind(#{ADDRESS.inspect}, 0)
          announce.call(server)
          loop do
            message, from = server.recvfrom(65_536)
            server.send(message, 0, from[3], from[1])
          end
        RUBY
      }.freeze

      attr_reader :address, :port

      # The server of +kind+ this process started, starting it on first use.
      def self.instance(kind = :reply)
        (@instances ||= {})[kind] ||= new(kind).tap { |server| at_exit { server.stop } }
      end

      def initialize(kind = :reply)
        @reader, writer = IO.pipe
        @pid = Process.spawn(RbConfig.ruby, "-e", ANNOUNCE + SERVES.fetch(kind), out: writer)
        writer.close
        @address = @reader.gets.chomp
        @port = Integer(@reader.gets)
      end

      # KILL, as Windows terminates a process on no other signal; the
      # server keeps nothing that needs closing. Answers how its process ended.
      def stop
        Process.kill(:KILL, @pid)
        _, status = Process.wait2(@pid)
        @reader.close
        status
      end
    end
  end
end
