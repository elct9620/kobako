# frozen_string_literal: true

require "test_helper"
require "weakref"

module Kobako
  # Unit tests for the credential replacing a placeholder as Ruby builds one.
  # What it sends is covered at the Sandbox#egress boundary in test/e2e.
  class CatalogEgressCredentialTest < Minitest::Test
    include Collector

    # A request carrying +headers+, each a [name, value] pair, as the guest
    # sends it to api.test over HTTPS.
    def request_with(*headers)
      Egress::Request.new(["api.test", 443], ["GET", "https", "/", nil], headers.map(&:freeze).freeze, nil)
    end

    def test_a_placeholder_named_by_a_symbol_is_found_as_its_text
      credential = Egress::Credential::Replace.new(:bearer, placeholder: :token) { "v" }

      assert_equal({ "authorization" => "Bearer v" }, credential.call(request_with(["authorization", "Bearer token"])),
                   "Kobako::Egress::Credential::Replace given a Symbol placeholder must replace its text in the header")
    end

    def test_a_credentials_header_is_matched_in_any_case
      credential = Egress::Credential::Replace.new("X-Api-Key", placeholder: "k") { "v" }

      assert_equal({ "x-api-key" => "v" }, credential.call(request_with(%w[x-api-key k])),
                   "Kobako::Egress::Credential::Replace naming a header must find it in any case, as the Rust " \
                   "SDK's does")
    end

    # A credential beside a WeakRef to its block. The block is made in this
    # frame, so once it returns only the credential refers to it.
    def credential_and_block
      block = -> { "v" }
      [Egress::Credential::Replace.new(:bearer, placeholder: "token", &block), WeakRef.new(block)]
    end

    def test_a_credential_keeps_its_block_from_being_collected
      credentials, blocks = Array.new(10) { credential_and_block }.transpose

      assert_equal credentials.size, still_reachable(*blocks).size,
                   "the block of each Kobako::Egress::Credential::Replace the Host App holds must outlive Ruby's " \
                   "garbage collection"
    end

    def test_a_credential_with_another_placement_is_refused
      assert_raises(ArgumentError, "Kobako::Egress::Credential::Replace with another placement must be refused") do
        Egress::Credential::Replace.new(:digest, placeholder: "x") { "y" }
      end
    end

    INVALID_PLACEMENTS = [[:bearer, ""], ["Host", "token"], ["x api key", "token"], ["", "token"]].freeze

    # @behavior NW-322
    def test_a_credential_no_request_could_carry_is_refused
      INVALID_PLACEMENTS.each do |placement, placeholder|
        assert_raises(ArgumentError,
                      "Kobako::Egress::Credential::Replace.new(#{placement.inspect}, placeholder: " \
                      "#{placeholder.inspect}) must be refused, since no request could carry it") do
          Egress::Credential::Replace.new(placement, placeholder:) { "secret" }
        end
      end
    end
  end
end
