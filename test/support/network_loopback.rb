# frozen_string_literal: true

require "socket"

# The loopback servers the network journeys under test/e2e/ reach, beside the
# Sandboxes that reach them.
module NetworkLoopback
  include NetworkSandboxes

  # A loopback server answering what it reads with its upcase, on a Ruby
  # Thread the guest's waits must let run.
  def with_upcase_server
    server = TCPServer.new("127.0.0.1", 0)
    thread = Thread.new do
      client = server.accept
      client.write(client.read.upcase)
      client.close
    end
    yield server.addr[1]
  ensure
    thread&.join(5)
    server&.close
  end

  # A loopback HTTP server answering every request with the status its path
  # names, as `/204` names 204, else 200, each with the reason "OK", and a
  # body of "ok" unless the request or the status carries none; it hands back
  # each request line and headers it saw.
  def with_serving_server
    server = TCPServer.new("127.0.0.1", 0)
    requests = Queue.new
    thread = Thread.new { loop { serve_status(server.accept, requests) } }
    yield server.addr[1], requests
  ensure
    thread&.kill
    server&.close
  end

  def serve_status(client, requests)
    head = read_head(client)
    requests << head
    status = head.first.to_s.split[1].to_s[%r{\A/(\d{3})\z}, 1] || "200"
    body = head.first.to_s.start_with?("HEAD") || %w[204 304].include?(status) ? "" : "ok"
    client.write("HTTP/1.1 #{status} OK\r\ncontent-length: #{body.bytesize}\r\n\r\n#{body}")
    client.close
  end

  # A loopback HTTP server answering one request with `created` and the body
  # it read, handing back the request line and headers it saw.
  def with_http_server
    server = TCPServer.new("127.0.0.1", 0)
    requests = Queue.new
    thread = Thread.new { serve_http_once(server.accept, requests) }
    yield server.addr[1], requests
  ensure
    thread&.join(5)
    server&.close
  end

  def serve_http_once(client, requests)
    head = read_head(client)
    length = head.find { |h| h.downcase.start_with?("content-length:") }.to_s.split(":").last.to_i
    body = length.positive? ? client.read(length) : ""
    requests << [head, body]
    client.write("HTTP/1.1 201 Created\r\ncontent-length: #{body.bytesize + 2}\r\nx-kind: test\r\n\r\nok#{body}")
    client.close
  end

  # A loopback server answering one request with +response+, written whole.
  def with_answering_server(response)
    server = TCPServer.new("127.0.0.1", 0)
    thread = Thread.new { answer_once(server.accept, response) }
    yield server.addr[1]
  ensure
    thread&.join(10)
    server&.close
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

  # A loopback server reading one connection to its end.
  def with_draining_server
    server = TCPServer.new("127.0.0.1", 0)
    thread = Thread.new { server.accept.then { |client| IO.copy_stream(client, IO::NULL) && client.close } }
    yield server.addr[1]
  ensure
    thread&.kill
    server&.close
  end

  # A loopback HTTP server answering each request with +body+.
  def with_repeating_http_server(body, headers = "")
    server = TCPServer.new("127.0.0.1", 0)
    response = "HTTP/1.1 200 OK\r\nconnection: close\r\n#{headers}content-length: #{body.bytesize}\r\n\r\n#{body}"
    thread = Thread.new { loop { answer_once(server.accept, response) } }
    yield server.addr[1]
  ensure
    thread&.kill
    server&.close
  end

  # A loopback server that only listens: the backlog takes each connect.
  def with_listening_server
    server = TCPServer.new("127.0.0.1", 0)
    yield server.addr[1]
  ensure
    server&.close
  end

  def answer_once(client, response)
    read_head(client)
    client.write(response)
    client.close
  end

  # The request line and headers, up to the blank line.
  def read_head(client)
    head = []
    while (line = client.gets) && line != "\r\n"
      head << line.chomp
    end
    head
  end
end
