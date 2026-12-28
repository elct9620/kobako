# frozen_string_literal: true

module Kobako
  # What the guest may reach out to, one named entry at a time; the guest
  # only connects out, never accepts. An entry is any object answering one or
  # more of +endpoints+, +resolve?+, +connect?+, +request?+, +headers+, and
  # +credentials+, or one Sandbox#egress builds from its block. Each of
  # +headers+ and +credentials+ is an object answering +call+:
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
    # The host is a name, an address, or a CIDR. <tt>*.example.com</tt> is
    # every name beneath +example.com+, and <tt>*</tt> every name; neither
    # holds a literal address, so a rule on one says nothing of an address
    # another endpoint opens, and neither leads to +:private+ or +:local+.
    #
    # An +:http+ endpoint's +rules+ say which methods and paths it allows and
    # denies; with none, it allows every request. An invocation refuses rules
    # on any other endpoint, which speaks no requests.
    #
    # Raises TypeError for a host neither a Symbol nor a String, and
    # ArgumentError for an empty host, a port outside 1 to 65535, a protocol
    # other than +:http+, +:tcp+, or +:udp+, or another address, by the rules
    # an invocation reads the endpoint with.
    class Endpoint < Data.define(:host, :port, :protocol, :addresses, :rules)
      def initialize(host:, port:, protocol: UNWRITTEN, addresses: UNWRITTEN, rules: UNWRITTEN)
        options = { protocol:, addresses:, rules: }.reject { |_, value| value.equal?(UNWRITTEN) }
        %i[addresses rules].each { |field| options[field] = [*options[field]].freeze if options.key?(field) }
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
    # where <tt>*</tt> stands for any text within one segment and <tt>**</tt>
    # for any number of segments. The character is written <tt>%2A</tt>. Each
    # is given as a Symbol or a String, and +:any+ is every method; another
    # class raises TypeError.
    #
    # A rule that would match nothing it was written for raises ArgumentError:
    # a path starting with neither <tt>/</tt> nor a <tt>**</tt> segment, holding a
    # query, a fragment, or a <tt>**</tt> amid a segment, or a method that is
    # <tt>*</tt> or no HTTP token.
    class HttpRule
      attr_reader :method, :path

      # Whether the rule allows what it matches, or denies it.
      def allow? = @allow

      def initialize(allow:, method:, path:)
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
        @rules << HttpRule.new(allow: true, method:, path:)
        self
      end

      # Deny +method+, or +:any+, on paths +path+ matches; a denial wins over
      # any allowance. Returns +self+.
      def deny(method, path)
        @rules << HttpRule.new(allow: false, method:, path:)
        self
      end

      def to_a = @rules.dup # :nodoc:
    end

    # What sets secret headers on a request bound to its entry's own
    # endpoints over HTTPS, as the request leaves. A subclass answers +call+,
    # as Replace does; any object answering +call+ plays it too.
    class Credential
      # The headers to set for +request+ as a Hash of names to values, or
      # +nil+ to set none. A StandardError it raises refuses the request.
      def call(request)
        raise NotImplementedError, "#{self.class} must answer call for #{request.class}"
      end

      # The credential replacing +placeholder+ in one header with the value
      # its block answers for a Request, or +nil+ to send nothing; a block
      # that raises refuses the request. The +placement+ is +:bearer+ or
      # +:basic+ for the +authorization+ header, or a header's name. The
      # native extension defines +initialize+ and +call+:
      #
      # [<tt>new(placement, placeholder:, &source)</tt>]
      #   A +placeholder+ neither a Symbol nor a String raises TypeError,
      #   and another +placement+ or no block raises ArgumentError.
      # [<tt>call(request)</tt>]
      #   The headers to set for +request+, asking the block only when the
      #   placement's header carries the placeholder once; a header carrying
      #   it more raises ArgumentError, which refuses the request. A subclass
      #   may answer +call+ its own way, and +super+ replaces as Replace does.
      class Replace < Credential
      end
    end

    # One HTTP request the guest sends, as a +request?+ policy, a header
    # rewrite, and a credential are handed it: the +host+ lowercase and the
    # +port+, the +method+ as sent, since a method is case-sensitive, the
    # +scheme+, the +path+ with no query, the +query+ without its <tt>?</tt>
    # or +nil+, and the +headers+ as ordered <tt>[name, value]</tt> pairs, each
    # name lowercase and each value binary as sent. The +body+ is a frozen
    # binary String only when the guest finished it within 64 KiB before the
    # request left, and +nil+ otherwise.
    class Request
      attr_reader :host, :port, :method, :scheme, :path, :query, :headers, :body

      def initialize(authority, line, headers, body) # :nodoc:
        @host, @port = authority
        @method, @scheme, @path, @query = line
        @headers = headers
        @body = body
        freeze
      end
    end

    # The entry a block given to Sandbox#egress builds, adding to the object
    # given beside it, as Faraday.new yields its builder. It collects what the
    # block declares; each invocation composes it with the given object, the
    # object's endpoints, header rewrites, credentials, and policies first,
    # any refusal winning.
    class Builder
      HOOKS = %i[resolve connect request].freeze # :nodoc:

      def initialize(entry = nil) # :nodoc:
        @entry = entry
        @endpoints = [] # : Array[Endpoint]
        @policies = HOOKS.to_h { |hook| [hook, []] } # : Hash[Symbol, Array[^(untyped) -> boolish]]
        @headers = [] # : Array[^(Request) -> Hash[String | Symbol, String?]]
        @credentials = [] # : Array[Credential]
      end

      # Let the guest reach +host+ on +port+, as Endpoint.new takes them.
      # Returns +self+.
      # A given block yields a Rules adding the methods and paths an +:http+
      # endpoint allows and denies.
      def endpoint(host, port:, protocol: UNWRITTEN, addresses: UNWRITTEN)
        rules = Rules.new
        yield rules if block_given?
        @endpoints << Endpoint.new(host:, port:, protocol:, addresses:,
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

      # Rewrite the headers of requests bound to this entry's endpoints, over
      # HTTP or HTTPS, with the block. It is handed a Request and answers a
      # Hash of header names to a value, or to +nil+ to remove the header; a
      # block that raises refuses the request. Its values are no secret, so a
      # TRACE takes them too. Returns +self+.
      def headers(&rewrite)
        raise ArgumentError, "a header rewrite needs a block" unless rewrite

        @headers << rewrite
        self
      end

      # Set a Credential::Replace's headers on requests bound to this
      # entry's endpoints over HTTPS, as Credential::Replace.new takes them:
      # it replaces +placeholder+ with the block's value. Returns +self+.
      def credential(placement, placeholder:, &source)
        @credentials << Credential::Replace.new(placement, placeholder:, &source)
        self
      end

      def to_native = [@entry, @endpoints, @headers, @credentials, @policies] # :nodoc:
    end
  end
end
