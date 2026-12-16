# frozen_string_literal: true

# The Sandboxes the network journeys under test/e2e/ run their guests in, each
# reaching a loopback server by the one entry it declares.
module NetworkSandboxes
  # A Sandbox whose one entry reaches each of +ports+ on loopback over TCP.
  def loopback_sandbox(*ports, **options)
    Kobako::Sandbox.new(wasm_path: E2eGuestHelper::REAL_WASM, **options).egress(:local) do |net|
      ports.each { |port| add_loopback_tcp(net, port) }
    end
  end

  # A Sandbox built with +options+ whose one entry reaches +port+ on loopback
  # over HTTP.
  def http_sandbox(port, **options)
    Kobako::Sandbox.new(wasm_path: E2eGuestHelper::REAL_WASM, **options).egress(:web) do |net|
      net.endpoint "127.0.0.1", port: port
    end
  end

  # A Sandbox whose one entry reaches `localhost` at +port+ over +protocol+,
  # its resolve policy +policy+ when given.
  def localhost_sandbox(port, protocol: :tcp, &policy)
    Kobako::Sandbox.new(wasm_path: E2eGuestHelper::REAL_WASM).egress(:local) do |net|
      net.endpoint "localhost", port: port, protocol: protocol, addresses: [:local]
      net.policy(:resolve, &policy) if policy
    end
  end

  # A Sandbox built with network: +mock+ and +options+, its one entry what
  # the block builds.
  def mock_sandbox(mock, **, &block)
    Kobako::Sandbox.new(wasm_path: E2eGuestHelper::REAL_WASM, network: mock, **).egress(:web, &block)
  end

  # A Kobako::Network::Mock built with +options+, answering each name of
  # +answers+ with its address.
  def mock_resolving(answers, **)
    Kobako::Network::Mock.new(**).tap do |mock|
      answers.each { |name, address| mock.resolve(name, to: address) }
    end
  end

  # Add a TCP endpoint at port 80 for each of +hosts+ to the entry +net+
  # builds.
  def add_tcp_hosts(net, *hosts)
    hosts.each { |host| net.endpoint host, port: 80, protocol: :tcp }
  end

  # Add a TCP endpoint at +port+ on loopback to the entry +net+ builds.
  def add_loopback_tcp(net, port)
    net.endpoint "127.0.0.1", port: port, protocol: :tcp, addresses: [:local]
  end

  # The addresses the host's resolver answers for `localhost`, asked as the
  # runtime asks it, with a trailing dot, in the order the runtime hands them
  # out. On a Unix host that is glibc's `getaddrinfo` rank: one no host
  # address reaches last, then IPv6 before IPv4, whatever order the host's
  # own resolver keeps. On Windows the runtime keeps the resolver's order. A
  # lookup in the guest hands out one virtual address for each, from the
  # bottom of 198.18.0.0/15.
  def localhost_answers
    answers = Addrinfo.getaddrinfo("localhost.", nil, nil, :STREAM).map(&:ip_address).uniq
    return answers if Gem.win_platform?

    local = Socket.ip_address_list
    answers.each_with_index.sort_by do |address, at|
      ip = Addrinfo.ip(address)
      [reachable_from?(ip, local) ? 0 : 1, ip.ipv4? ? 1 : 0, at]
    end.map(&:first)
  end

  # Whether the host holds an address +ip+ can be reached from, as glibc's
  # destination rule reads it: an IPv4 one for IPv4, `::1` for `::1`, and a
  # global IPv6 one for any other IPv6.
  def reachable_from?(ip, local)
    return local.any?(&:ipv4?) if ip.ipv4?
    return local.any?(&:ipv6_loopback?) if ip.ipv6_loopback?

    local.any? { |own| global_ipv6?(own) }
  end

  # Whether +own+ is an IPv6 address beyond the host's loopback and links.
  def global_ipv6?(own)
    own.ipv6? && !own.ipv6_loopback? && !own.ipv6_linklocal?
  end

  # A Sandbox whose one entry reaches `localhost` at +port+ over +protocol+,
  # leading only to 127.0.0.1, so each address the host answers before it is
  # refused. Fails unless the host answers another address first, since only
  # then does a guest have an address to try past.
  def localhost_ipv4_only_sandbox(port, protocol:)
    unless localhost_answers.index("127.0.0.1").to_i.positive?
      flunk "the host's resolver must answer another address for localhost before 127.0.0.1, " \
            "got #{localhost_answers.inspect}"
    end
    Kobako::Sandbox.new(wasm_path: E2eGuestHelper::REAL_WASM).egress(:local) do |net|
      net.endpoint "localhost", port: port, protocol: protocol, addresses: ["127.0.0.1/32"]
    end
  end

  # The virtual address a guest's lookup of `localhost` hands out for +real+.
  def localhost_virtual_address(real)
    index = localhost_answers.index(real) or
      flunk "the host's resolver answers #{localhost_answers.inspect} for localhost, without #{real}"
    "198.18.0.#{index}"
  end

  # A port other than +port+, within the 16 bits a port holds whichever port
  # the server was given.
  def other_port(port)
    port ^ 1
  end
end
