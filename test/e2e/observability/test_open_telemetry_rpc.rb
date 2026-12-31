# frozen_string_literal: true

require "test_helper"
require "opentelemetry/sdk"
require "support/greets"

# E2E — the words the OpenTelemetry subscriber gives a Service call: an RPC
# client span as the semantic conventions name one, started with what a
# sampler reads.
class TestObservabilityOpenTelemetryRpc < Minitest::Test
  include E2eGuestHelper
  include ExportedSpans

  def setup
    @sampler = ExportedSpans::KeepsStarts.new
    @subscriber = Kobako::OpenTelemetry::Subscriber.new(tracer_provider: exporting_provider(sampler: @sampler))
  end

  def audited_run
    Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0).bind("Host::Audit", -> { 1 }).eval("Host::Audit.call")
  end

  # @behavior OB-071
  def test_a_span_starts_with_what_its_entry_carried
    export_span(audited_run, "Host::Audit/call")

    assert_equal({ "rpc.system.name" => "kobako", "rpc.method" => "Host::Audit/call" },
                 @sampler.start_attributes["Host::Audit/call"],
                 "a guest's Host::Audit.call must start its span with rpc.system.name and rpc.method, " \
                 "so a sampler reads them")
  end

  # @behavior OB-116
  def test_a_service_call_becomes_an_rpc_client_span_named_by_its_method
    span = export_span(audited_run, "Host::Audit/call")

    assert_equal [:client, { "rpc.system.name" => "kobako", "rpc.method" => "Host::Audit/call" }],
                 [span&.kind, span&.attributes],
                 "a guest's Host::Audit.call must become a client span named Host::Audit/call carrying " \
                 "only rpc.system.name kobako and rpc.method Host::Audit/call"
  end

  # @behavior OB-117
  def test_a_call_to_a_handle_becomes_an_rpc_client_span_named_by_its_system
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0)
                             .bind("Factory::Make", ->(name) { Greets.new(name) })
    span = export_span(sandbox.eval('Factory::Make.call("Bob").greet'), "kobako")
    expected = { "rpc.system.name" => "kobako", "rpc.method" => "_OTHER", "rpc.method_original" => "greet" }

    assert_equal [:client, expected], [span&.kind, span&.attributes],
                 "a guest's greet on a Handle a Service answered must become a client span named kobako " \
                 "carrying rpc.method _OTHER and rpc.method_original greet"
  end
end
