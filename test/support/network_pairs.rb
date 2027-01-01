# frozen_string_literal: true

require "socket"

# The peers the network journeys under test/e2e/ answer a guest's TCP dials
# through: a Mock pairs each dial to 127.0.0.1 at PORT, and the test holds the
# other end, so no host port is listened on or let go of. Each serves as the
# loopback server of the same name in NetworkLoopback does.
module NetworkPairs
  include NetworkLoopback
  include TlsLoopback

  # The address and port each pair answers; the guest dials and reads back
  # these, and no host socket holds the port.
  ADDRESS = "127.0.0.1"
  PORT = 8080

  # The public address SERVER_NAME resolves to for a TLS peer.
  TLS_ADDRESS = "93.184.216.34"

  # A peer answering what it reads with its upcase.
  def with_upcase_peer(**, &block)
    with_peers(lambda { |peer|
      peer.write(peer.read.upcase)
      peer.close
    }, **, &block)
  end

  # +count+ peers answering each request with the status its path names,
  # handing back each request line and headers they saw.
  def with_serving_peers(count, &block)
    requests = Queue.new
    with_peers(->(peer) { serve_status(peer, requests) }, count:) { |port, mock| yield port, requests, mock }
  end

  # A peer answering one request with `created` and the body it read,
  # handing back the request line and headers it saw.
  def with_http_peer
    requests = Queue.new
    with_peers(->(peer) { serve_http_once(peer, requests) }) { |port, mock| yield port, requests, mock }
  end

  # +count+ peers each answering one request with 200 and "ok", or no body
  # to a HEAD, handing back each request's line, body, and headers.
  def with_recording_peers(count)
    requests = Queue.new
    with_peers(->(peer) { record_request(peer, requests) }, count:) { |port, mock| yield port, requests, mock }
  end

  # +count+ peers each answering one request with +response+, written whole.
  def with_answering_peers(response, count: 1, &block)
    with_peers(->(peer) { answer_once(peer, response) }, count:, &block)
  end

  # The request line and body of each of the next +count+ requests.
  def take_requests(requests, count)
    Array.new(count) { requests.pop.first(2) }
  end

  # A peer that takes the connect and never reads nor answers.
  def with_idle_peer(&block)
    with_peers(nil, &block)
  end

  # A peer that resets its connection once it reads a line.
  def with_resetting_peer(&block)
    with_peers(lambda { |peer|
      peer.gets
      peer.setsockopt(Socket::SOL_SOCKET, Socket::SO_LINGER, [1, 0].pack("ii"))
      peer.close
    }, &block)
  end

  # A peer ending TLS as SERVER_NAME, which a Mock trusting the test's own
  # CA resolves to TLS_ADDRESS, answering one request at 443 with 200 and no
  # body, handing back its request line and headers.
  def with_tls_peer
    ca, cert, key = issued_by_a_ca
    mock = Kobako::Network::Mock.new(trusted_ca: ca.to_pem)
    mock.resolve(SERVER_NAME, to: TLS_ADDRESS)
    requests = Queue.new
    serve = ->(peer) { serve_tls(peer, tls_context(cert, key), requests) }
    with_peers(serve, at: [TLS_ADDRESS, 443], mock:) { |port, _| yield port, requests, mock }
  end

  # A Mock pairing +count+ dials to the address and port +at+ names, ADDRESS
  # at PORT unless told, each peer served by +serve+ on a Thread of its own,
  # yielded with that port. The peers the guest dialed are awaited once the
  # block returns; the rest are closed unread.
  def with_peers(serve, count: 1, at: [ADDRESS, PORT], mock: Kobako::Network::Mock.new)
    peers = Array.new(count) { mock.pair(*at) }
    threads = serve ? peers.map { |peer| start_serve(peer, serve) } : []
    yield at.last, mock
  ensure
    settle_peers(mock, peers, threads, at)
  end

  private

  def record_request(peer, requests)
    line, *headers = read_head(peer)
    return peer.close unless line

    requests << [line, read_content(peer, headers), headers]
    body = line.start_with?("HEAD") ? "" : "ok"
    peer.write("HTTP/1.1 200 OK\r\ncontent-length: #{body.bytesize}\r\n\r\n#{body}")
    peer.close
  end

  # The body +headers+ announce a length for, or nil.
  def read_content(peer, headers)
    length = headers.find { |h| h.downcase.start_with?("content-length:") }.to_s.split(":").last.to_i
    peer.read(length) if length.positive?
  end

  def start_serve(peer, serve)
    Thread.new do
      Thread.current.report_on_exception = false
      serve.call(peer)
    rescue IOError, SystemCallError
      nil
    end
  end

  # Await the threads of the peers the guest dialed, then close every peer.
  def settle_peers(mock, peers, threads, at)
    return unless peers

    dial_count = mock.dialed_addresses.count { |address| address == at }
    threads.first(dial_count).each do |thread|
      thread.join(5) or flunk "a dialed peer never finished serving within 5 seconds"
    end
    peers.each(&:close)
    threads.each(&:join)
  end

  def serve_tls(peer, context, requests)
    tls = OpenSSL::SSL::SSLSocket.new(peer, context)
    tls.accept
    requests << read_head(tls)
    tls.write("HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
    tls.close
  rescue OpenSSL::SSL::SSLError
    nil
  end
end
