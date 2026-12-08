# frozen_string_literal: true

module Kobako
  # The network a Sandbox is built on. A test hands Sandbox.new a Mock as
  # +network:+, so the guest's names answer from a table and its dials reach
  # a server the test runs. The egress rules judge the Mock's answers as they
  # judge the host's:
  #
  #   mock = Kobako::Network::Mock.new
  #   mock.resolve("api.example.com", to: "93.184.216.34")
  #   mock.route("93.184.216.34", 443, to: ["127.0.0.1", server.addr[1]])
  #   sandbox = Kobako::Sandbox.new(network: mock)
  #
  # [<tt>Mock.new(interface_addrs: [], trusted_ca: nil)</tt>]
  #   The host's own addresses, which the rules count as local; +nil+ for a
  #   host that cannot say them, so every connect to a name is refused.
  #   +trusted_ca+ is a PEM string of the CAs a guest's HTTPS trusts in place
  #   of the OS's store, so a test's own server passes TLS. A CA's own
  #   certificate never ends a chain, so a server's certificate must be one
  #   a CA issued, or self-signed without the CA flag. Raises ArgumentError
  #   for text holding no certificate, or one no root can be.
  # [<tt>resolve(name, to: address)</tt>, <tt>resolve(name, to: [address, ...])</tt>]
  #   What a lookup of +name+ answers from now on; a name with no answer
  #   resolves to nothing. The name reads as a guest's lookup reads it, so
  #   case, the root's dot, and an IDN's spelling do not matter. Raises
  #   ArgumentError for a host no lookup asks, such as an address.
  # [<tt>route(address, port, to: [address, port], protocol: :tcp)</tt>]
  #   Where a dial over +protocol+, +:tcp+ or +:udp+, goes instead. A dial
  #   with no route for its protocol is refused, so nothing reaches the host
  #   network unasked; a UDP socket is refused as it connects.
  # [<tt>refuse(address, port, errno, protocol: :tcp)</tt>]
  #   Fails a dial over +protocol+ as a host socket failing with +errno+
  #   does: an Errno class such as Errno::ECONNRESET, or a subclass of one,
  #   read by its name so it fails alike on every host. Raises ArgumentError
  #   for a class no Errno class is behind, or an errno kobako never answers.
  # [<tt>hold(name) { ... }</tt>]
  #   Keeps each lookup of +name+ waiting until the block returns or raises,
  #   +name+ read as +resolve+ reads it.
  # [<tt>pair(address, port)</tt>]
  #   The test's end of a connected pair, as a TCPSocket the test reads and
  #   writes as the server would, without listening. The next TCP dial to
  #   the address takes the other end, ahead of any route or refusal; each
  #   dial takes one pair, the oldest first. The test's end reads end of file
  #   once the guest closes, and a pair no dial took closes with the Mock. A
  #   pair is the guest's of the process that made it: a forked child's dial
  #   closes the ones it inherited and takes none.
  # [+lookups+, +dialed_addresses+]
  #   Each name asked, and each <tt>[address, port]</tt> dialed, in order.
  module Network
  end
end
