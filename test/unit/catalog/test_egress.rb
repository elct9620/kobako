# frozen_string_literal: true

require "test_helper"

module Kobako
  # Unit tests for an egress entry as the Catalog holds it: one Grant per
  # name, judged only against its own kind, and its endpoints' defaults.
  # Behavioural coverage at the Sandbox#egress boundary lives in
  # test/e2e/test_egress.rb.
  class CatalogEgressTest < Minitest::Test
    def setup
      @grants = Catalog::Grants.new
    end

    def entry(name, &builder)
      Catalog::Egress.new(name: name, entry: nil, &builder)
    end

    # @behavior NW-002
    def test_a_name_given_twice_is_refused
      @grants.register(entry(:github))

      assert_raises(ArgumentError, "Sandbox#egress of a name already given must be refused") do
        @grants.register(entry("github"))
      end
    end

    # @behavior NW-003
    def test_a_name_and_a_mount_path_never_meet
      @grants.register(Catalog::Mount.new(at: "/data", access: :read, filesystem: Filesystem::Tmpfs.new, policy: nil))
      @grants.register(entry("/data"))

      assert_equal [1, 1], @grants.entries.map(&:size),
                   "Sandbox#egress naming a path Sandbox#mount took must stand beside the Mount"
    end

    # @behavior NW-007
    def test_an_endpoint_reaches_http_and_public_addresses_unless_written_otherwise
      endpoint = Egress::Endpoint.new(host: "api.example.com", port: 443)

      assert_equal [:http, [:public]], [endpoint.protocol, endpoint.addresses],
                   "Kobako::Egress::Endpoint.new with only a host and a port must speak HTTP to the public set"
      assert [endpoint.host, endpoint.addresses, endpoint.rules].all?(&:frozen?),
             "Kobako::Egress::Endpoint.new must hold its host, addresses, and rules frozen, as data"
    end

    # @behavior NW-007
    def test_a_built_endpoint_takes_the_same_defaults
      built = Egress::Builder.new.endpoint("api.example.com", port: 443).to_native[1].first

      assert_equal Egress::Endpoint.new(host: "api.example.com", port: 443, rules: []), built,
                   "Sandbox#egress's builder endpoint with only a host and a port must read as " \
                   "Kobako::Egress::Endpoint.new does"
      assert_raises(ArgumentError, "the builder's endpoint must refuse rules:, which its block writes") do
        Egress::Builder.new.endpoint("api.example.com", port: 443, rules: [])
      end
    end

    MALFORMED_ENDPOINTS = [
      { host: "", port: 443 },
      { host: "api.example.com", port: 0 },
      { host: "api.example.com", port: 70_000 },
      { host: "api.example.com", port: 443, protocol: :ftp },
      { host: "api.example.com", port: 443, addresses: [:carrier] },
      { host: "api.example.com", port: 443, addresses: ["not-an-address"] }
    ].freeze

    # @behavior NW-008
    def test_an_empty_name_or_a_malformed_endpoint_is_refused
      assert_raises(ArgumentError, "Sandbox#egress with an empty name must be refused") { entry("") }
      MALFORMED_ENDPOINTS.each do |fields|
        assert_raises(ArgumentError, "Kobako::Egress::Endpoint.new(#{fields}) must be refused") do
          Egress::Endpoint.new(**fields)
        end
      end
    end

    TEXT_OF_ANOTHER_CLASS = {
      "Endpoint.new(host: 123)" => -> { Egress::Endpoint.new(host: 123, port: 443) },
      "HttpRule.new(method: 42)" => -> { Egress::HttpRule.new(allow: true, method: 42, path: "/") },
      "HttpRule.new(path: 42)" => -> { Egress::HttpRule.new(allow: true, method: :get, path: 42) },
      "Credential::Replace.new(placeholder: 42)" => -> { Egress::Credential::Replace.new(:bearer, placeholder: 42) { "v" } }
    }.freeze

    # @behavior NW-216
    def test_an_endpoint_rule_or_credential_text_of_another_class_raises_type_error
      TEXT_OF_ANOTHER_CLASS.each do |call, build|
        assert_raises(TypeError, "Kobako::Egress::#{call} must raise TypeError, as text of another class") do
          build.call
        end
      end
    end

    # A request carrying +headers+, each a [name, value] pair, as the guest
    # sends it to api.test over HTTPS.
    def request_with(*headers)
      Egress::Request.new(["api.test", 443], ["GET", "https", "/", nil], headers.map(&:freeze).freeze, nil)
    end

    def test_a_rule_named_by_a_symbol_reads_back_as_its_text
      rule = Egress::HttpRule.new(allow: true, method: :get, path: :"/a")

      assert_equal %w[GET /a], [rule.method, rule.path],
                   "a Symbol given as a rule's method or path must read back as its text"
    end

    def test_a_placeholder_named_by_a_symbol_is_found_as_its_text
      credential = Egress::Credential::Replace.new(:bearer, placeholder: :token) { "v" }

      assert_equal({ "authorization" => "Bearer v" }, credential.call(request_with(["authorization", "Bearer token"])),
                   "Kobako::Egress::Credential::Replace given a Symbol placeholder must replace its text in the header")
    end

    def test_a_rule_names_its_method_in_uppercase_or_nil_for_any
      rules = Egress::Rules.new.allow(:get, "/repos/**").deny(:any, "/admin").to_a

      assert_equal [[true, "GET", "/repos/**"], [false, nil, "/admin"]],
                   rules.map { |rule| [rule.allow?, rule.method, rule.path] },
                   "Rules#allow :get must read back as GET, and Rules#deny :any as nil, the rule for any method"
    end

    def test_a_credentials_header_is_matched_in_any_case
      credential = Egress::Credential::Replace.new("X-Api-Key", placeholder: "k") { "v" }

      assert_equal({ "x-api-key" => "v" }, credential.call(request_with(%w[x-api-key k])),
                   "Kobako::Egress::Credential::Replace naming a header must find it in any case, as the Rust " \
                   "SDK's does")
    end

    def test_a_credential_with_another_placement_is_refused
      assert_raises(ArgumentError, "Kobako::Egress::Credential::Replace with another placement must be refused") do
        Egress::Credential::Replace.new(:digest, placeholder: "x") { "y" }
      end
    end

    def test_a_policy_for_an_unknown_hook_is_refused
      assert_raises(ArgumentError,
                    "Builder#policy for a hook other than :resolve, :connect, or :request must be refused") do
        Catalog::Egress.new(name: :guard, entry: nil) { |net| net.policy(:listen) { true } }
      end
    end
  end
end
