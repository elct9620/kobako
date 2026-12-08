# frozen_string_literal: true

module Kobako
  # The network a Sandbox gives the guest, one named entry at a time. An entry
  # is any object answering one or more of +endpoints+, +resolve?+,
  # +connect?+, +request?+, and +credentials+, or one Sandbox#network builds
  # from its block:
  #
  #   sandbox.network(:github) do |net|
  #     net.endpoint "api.github.com", port: 443
  #     net.endpoint "cache.internal", port: 6379, protocol: :tcp, addresses: [:private]
  #   end
  #
  # A test hands Sandbox.new a Mock as +network:+, so the guest's names
  # answer from a table and its dials reach a server the test runs. The
  # rules judge the Mock's answers as they judge the host's:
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
    # What a keyword nobody wrote reads as, so the runtime's contract alone
    # gives its default.
    UNWRITTEN = Object.new.freeze # :nodoc:
    private_constant :UNWRITTEN

    # What the guest may reach: a +host+ and a +port+, the +protocol+ it
    # speaks, and the +addresses+ the host's name may lead to. Unless written
    # otherwise it speaks +:http+ and leads only to +:public+ addresses. Each
    # address is +:public+, +:private+, +:local+, or a CIDR as a String or an
    # IPAddr.
    #
    # An +:http+ endpoint's +rules+ say which methods and paths it allows and
    # denies; with none, it allows every request.
    #
    # Raises TypeError for a host neither a Symbol nor a String, and
    # ArgumentError for an empty host, a port outside 1 to 65535, a protocol
    # other than +:http+, +:tcp+, or +:udp+, or another address, by the rules
    # an invocation reads the endpoint with.
    class Endpoint < Data.define(:host, :port, :protocol, :addresses, :rules)
      def initialize(host:, port:, protocol: UNWRITTEN, addresses: UNWRITTEN, rules: UNWRITTEN)
        options = { protocol:, addresses:, rules: }.reject { |_, value| value.equal?(UNWRITTEN) }
        %i[addresses rules].each { |field| options[field] = Array(options[field]).freeze if options.key?(field) }
        host, port, protocol, addresses, rules = Network.normalize_endpoint(host, port, options)
        super
      end
    end

    # One connection the guest asks for, as a +connect?+ policy is handed it:
    # the +host+ it named, a name or a literal address, its +port+, and its
    # +protocol+. The host is never a real address a name resolved to.
    class Connection < Data.define(:host, :port, :protocol); end

    # One rule an +:http+ endpoint judges a request by: whether it allows or
    # denies, its +method+ uppercase or +nil+ for any, and a +path+ pattern,
    # where <tt>*</tt> stands for one segment and <tt>**</tt> for any number.
    # Each is given as a Symbol or a String; another class raises TypeError.
    class HttpRule
      attr_reader :method, :path

      # Whether the rule allows what it matches, or denies it.
      def allow? = @allow

      def initialize(allow:, method:, path:)
        method = nil if method == :any
        @allow, @method, @path = Network.normalize_rule(allow ? true : false, method, path)
        @method&.freeze
        @path.freeze
        freeze
      end
    end

    # The rules a block given to Builder#endpoint adds to its endpoint.
    class Rules
      def initialize # :nodoc:
        @rules = [] # : Array[HttpRule]
      end

      # Allow +method+, or +:any+, on paths +path+ matches. Returns +self+.
      def allow(method, path)
        @rules << HttpRule.new(allow: true, method: method, path: path)
        self
      end

      # Deny +method+, or +:any+, on paths +path+ matches; a denial wins over
      # any allowance. Returns +self+.
      def deny(method, path)
        @rules << HttpRule.new(allow: false, method: method, path: path)
        self
      end

      def to_a = @rules.dup # :nodoc:
    end

    # A value the Host App hands no guest, swapped in place of +placeholder+ in
    # one header of a request bound to its entry's own endpoints. The
    # +placement+ is +:bearer+ or +:basic+ for the +authorization+ header, or a
    # header's name. The block answers the value for a Request, or +nil+ to
    # send nothing, as the request leaves; a block that raises refuses the
    # request. A +placeholder+ neither a Symbol nor a String raises TypeError.
    class Credential
      attr_reader :placement, :placeholder

      def initialize(placement, placeholder:, &source)
        raise ArgumentError, "a credential needs a block answering its value" unless source

        @placement = placement.is_a?(String) ? placement.dup.freeze : placement
        @placeholder = Network.normalize_credential(@placement, placeholder).freeze
        @source = source
      end

      # The value for +request+, or +nil+ to send nothing; raising refuses it.
      def value(request) = @source.call(request)
    end

    # One HTTP request the guest sends, as a +request?+ policy is handed it:
    # the +host+ lowercase and the +port+, the +method+ as sent, since a
    # method is case-sensitive, the +scheme+, the +path+ with no query, and
    # the +header_names+ lowercase, never a header's value.
    class Request
      attr_reader :host, :port, :method, :scheme, :path, :header_names

      def initialize(authority, method, scheme, path, header_names) # :nodoc:
        @host, @port = authority
        @method = method
        @scheme = scheme
        @path = path
        @header_names = header_names
        freeze
      end
    end

    # The entry a block given to Sandbox#network builds, adding to the object
    # given beside it, as Faraday.new yields its builder. It collects what the
    # block declares; each invocation composes it with the given object, the
    # object's endpoints, credentials, and policies first, any refusal
    # winning.
    class Builder
      HOOKS = %i[resolve connect request].freeze # :nodoc:

      def initialize(entry = nil) # :nodoc:
        @entry = entry
        @endpoints = [] # : Array[Endpoint]
        @policies = HOOKS.to_h { |hook| [hook, []] } # : Hash[Symbol, Array[^(untyped) -> boolish]]
        @credentials = [] # : Array[Credential]
      end

      # Let the guest reach +host+ on +port+, as Endpoint.new takes them.
      # Returns +self+.
      # A given block yields a Rules adding the methods and paths an +:http+
      # endpoint allows and denies.
      def endpoint(host, port:, protocol: UNWRITTEN, addresses: UNWRITTEN)
        rules = Rules.new
        yield rules if block_given?
        @endpoints << Endpoint.new(host: host, port: port, protocol: protocol, addresses: addresses,
                                   rules: rules.to_a)
        self
      end

      # Judge each decision +hook+ names with the block; a falsy answer or a
      # raised StandardError refuses. +:resolve+ hands the block the name a
      # lookup asks for, lowercase with no trailing dot and an IDN as its
      # A-label, +:connect+ a Connection, and +:request+ a Request. Raises
      # ArgumentError for another hook. Returns +self+.
      def policy(hook, &block)
        unless HOOKS.include?(hook)
          raise ArgumentError,
                "a policy hook must be one of #{HOOKS.inspect}, got #{hook.inspect}"
        end
        raise ArgumentError, "a policy needs a block" unless block

        @policies.fetch(hook) << block
        self
      end

      # Swap a Credential's value in place of +placeholder+ in requests bound
      # to this entry's endpoints. Returns +self+.
      def credential(placement, placeholder:, &source)
        @credentials << Credential.new(placement, placeholder: placeholder, &source)
        self
      end

      def to_native = [@entry, @endpoints, @credentials, @policies] # :nodoc:
    end
  end
end
