# frozen_string_literal: true

# A script's HTTPS GET to SERVER_NAME ending at a peer the test holds,
# through a Mock trusting the test's own CA, and the headers the peer read
# once TLS ended.
module HttpsHeaders
  include NetworkPairs

  # The script's HTTPS GET of +path+ to SERVER_NAME with +headers+, as the
  # status code, or the class of what it raised.
  REQUEST = <<~RUBY
    begin
      Net::HTTP.start(%<name>p, 443, use_ssl: true) { |http| http.get(%<path>p, %<headers>p).code }
    rescue StandardError => e
      e.class.to_s
    end
  RUBY

  # The code and the headers the peer read from the script's HTTPS request of
  # +path+ with +headers+, through the Sandbox the block builds on a Mock.
  def sent_through(path, headers)
    seen = nil
    script = format(REQUEST, name: SERVER_NAME, path: path, headers: headers)
    code = with_tls_peer do |_, peer_saw, mock|
      seen = peer_saw
      yield(mock).eval(script).value
    end
    [code, header_values(seen.pop(timeout: 0) || [])]
  end

  # Each header line of +head+ by its lowercase name.
  def header_values(head)
    head.drop(1).to_h { |line| line.split(": ", 2).then { |name, value| [name.downcase, value] } }
  end
end
