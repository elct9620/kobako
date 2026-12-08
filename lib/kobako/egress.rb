# frozen_string_literal: true

module Kobako
  # What the guest may reach out to, one named entry at a time; the guest
  # only connects out, never accepts. An entry is any object answering one or
  # more of +endpoints+, +resolve?+, +connect?+, +request?+, and
  # +credentials+, or one Sandbox#egress builds from its block:
  #
  #   sandbox.egress(:github) do |egress|
  #     egress.endpoint "api.github.com", port: 443
  #     egress.endpoint "cache.internal", port: 6379, protocol: :tcp, addresses: [:private]
  #   end
  module Egress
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
        host, port, protocol, addresses, rules = Egress.normalize_endpoint(host, port, options)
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
        @allow, @method, @path = Egress.normalize_rule(allow ? true : false, method, path)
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
        @placeholder = Egress.normalize_credential(@placement, placeholder).freeze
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

    # The entry a block given to Sandbox#egress builds, adding to the object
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
