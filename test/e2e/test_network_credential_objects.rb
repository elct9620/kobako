# frozen_string_literal: true

require "test_helper"
require "weakref"

# E2E — credentials of the Host App's own making: any object answering call,
# and subclasses of Kobako::Egress::Credential, asked as a bound HTTPS request
# leaves, the peer reading what the host sent once TLS ended.
class TestE2ENetworkCredentialObjects < Minitest::Test
  include E2eGuestHelper
  include HttpsHeaders
  include Collector

  # A credential of the Host App's own: it answers +headers+ for each request
  # it is handed, counting how often it is asked.
  class HeaderVault
    attr_reader :call_count

    def initialize(headers)
      @headers = headers
      @call_count = 0
    end

    def call(_request)
      @call_count += 1
      @headers
    end
  end

  # An entry of the Host App's own reaching SERVER_NAME at 443 with +vault+
  # as its one credential.
  VaultEntry = Struct.new(:vault) do
    def endpoints = [Kobako::Egress::Endpoint.new(host: SERVER_NAME, port: 443)]
    def credentials = [vault]
  end

  # The headers the peer read from the script's HTTPS request with +headers+
  # through an entry whose one credential is +vault+.
  def headers_from(vault, headers = {})
    sent_through("/api/repos", headers) do |mock|
      Kobako::Sandbox.new(wasm_path: E2eGuestHelper::REAL_WASM, network: mock).egress(:web, VaultEntry.new(vault))
    end.last
  end

  # @behavior NW-281
  def test_any_object_answering_call_is_a_credential
    setting = HeaderVault.new({ "x-api-key" => "s3cret" })
    silent = HeaderVault.new(nil)
    answers = [headers_from(setting)["x-api-key"], setting.call_count,
               headers_from(silent).key?("x-api-key"), silent.call_count]

    assert_equal ["s3cret", 1, false, 1], answers,
                 "an object answering call given as an entry's credential must be asked once for a bound HTTPS " \
                 "request and its Hash's headers reach the server, and one answering nil must send none"
  end

  # An entry making its header rewrite and its credential anew each time it is
  # asked, leaving a WeakRef to each in +refs+ alone.
  MakesEachAnew = Struct.new(:refs) do
    def headers = [new_vault]
    def credentials = [new_vault]
    def new_vault = HeaderVault.new({}).tap { |vault| refs << WeakRef.new(vault) }
  end

  # An Array an entry answered may stay on the stack and keep what it holds,
  # so ten entries each answer one of their own.
  def test_what_an_entry_answers_outlives_collection_while_its_run_goes_on
    refs = []
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    10.times { |nth| sandbox.egress(:"web#{nth}", MakesEachAnew.new(refs)) }
    sandbox.bind("Host::Reachable", -> { still_reachable(*refs).size })

    assert_equal 20, sandbox.eval("Host::Reachable.call").value,
                 "the header rewrite and the credential each egress entry answered must outlive Ruby's garbage " \
                 "collection until the run that may ask them ends"
  end

  # A Replace adding +x-extra+ to the headers its own replacement sets.
  class AddingReplace < Kobako::Egress::Credential::Replace
    def call(request) = (super || {}).merge("x-extra" => "added")
  end

  # @behavior NW-282
  def test_a_credential_subclass_is_asked_its_own_call
    headers = [AddingReplace, Class.new(Kobako::Egress::Credential::Replace)].map do |replace|
      headers_from(replace.new(:bearer, placeholder: "kobako-token") { "s3cret" },
                   { "Authorization" => "Bearer kobako-token" }).values_at("authorization", "x-extra")
    end

    assert_equal [["Bearer s3cret", "added"], ["Bearer s3cret", nil]], headers,
                 "a subclass of Kobako::Egress::Credential::Replace must be asked its own call, and one leaving " \
                 "call alone must set only the secret in place of its placeholder"
  end

  # @behavior NW-282
  def test_a_credential_without_its_own_call_raises_not_implemented_error
    assert_raises(NotImplementedError, "a Kobako::Egress::Credential without its own call must raise " \
                                       "NotImplementedError to the Host App") do
      headers_from(Class.new(Kobako::Egress::Credential).new)
    end
  end
end
