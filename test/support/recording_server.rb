# frozen_string_literal: true

# A loopback HTTP server for a test that reads what each request carried,
# beside NetworkLoopback's, whose servers read only the request head.
module RecordingServer
  # A loopback HTTP server answering every request with 200 and "ok", or no
  # body to a HEAD; it hands back each request's line, body, and headers.
  def with_recording_server
    server = TCPServer.new("127.0.0.1", 0)
    seen = Queue.new
    thread = Thread.new { loop { record_request(server.accept, seen) } }
    yield server.addr[1], seen
  ensure
    thread&.kill
    server&.close
  end

  def record_request(client, seen)
    line, *headers = read_head(client)
    return client.close unless line

    seen << [line, read_content(client, headers), headers]
    body = line.start_with?("HEAD") ? "" : "ok"
    client.write("HTTP/1.1 200 OK\r\ncontent-length: #{body.bytesize}\r\n\r\n#{body}")
    client.close
  end

  # The body +headers+ announce a length for, or nil.
  def read_content(client, headers)
    length = headers.find { |h| h.downcase.start_with?("content-length:") }.to_s.split(":").last.to_i
    client.read(length) if length.positive?
  end

  # The request line and body of each of the next +count+ requests.
  def recorded(seen, count)
    Array.new(count) { seen.pop.first(2) }
  end
end
