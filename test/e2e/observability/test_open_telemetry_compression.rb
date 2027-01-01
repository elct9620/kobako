# frozen_string_literal: true

require "test_helper"
require "delegate"
require "opentelemetry/sdk"

# E2E — the callbacks of a real Guest Binary's run as the OpenTelemetry
# subscriber sends them: a count on the span around them, or a span for each
# one worth a look.
class TestObservabilityOpenTelemetryCompression < Minitest::Test
  include CallbackSpans
  include E2eGuestHelper
  include ExportedSpans
  include NetworkSandboxes

  CALLBACKS = %w[egress:credential egress:headers egress:policy filesystem:call mount:policy service:yield].freeze

  # An Execution whose callbacks each took +seconds+, so whether one is short
  # is the test's to say and not the machine's.
  class RetimesCallbacks < SimpleDelegator
    def initialize(execution, seconds)
      super(execution)
      @seconds = seconds
    end

    def events
      entries = super.select { |event| event.phase == :entry && CALLBACKS.include?(event.name) }.to_h { [_1.id, _1] }
      super.map do |event|
        entry = entries[event.id] if event.phase == :exit
        entry ? event.with(time: entry.time + @seconds) : event
      end
    end
  end

  # A subscriber keeping the Execution of a run however it ended.
  class KeepsExecution
    attr_reader :execution

    def emit(execution, _error) = @execution = execution
  end

  # A Ruby Filesystem of this file alone.
  class OwnFile
    def stat(_path) = File.stat(__FILE__)
    def open(_path, _flags) = File.open(__FILE__)
  end

  def setup
    @subscriber = Kobako::OpenTelemetry::Subscriber.new(tracer_provider: exporting_provider)
    @run_subscriber = KeepsExecution.new
  end

  def export(execution)
    @subscriber.emit(execution, nil)
    exporter.finished_spans
  end

  # A Sandbox that asks a callback of each kind.
  def asking_sandbox
    sandbox = mock_sandbox(mock_resolving({ "api.test" => "93.184.216.34" }), sample_rate: 1.0) do |net|
      net.endpoint "api.test", port: 443
      net.policy(:connect) { true }
      net.headers { { "x-tenant" => "acme" } }
      net.credential(:bearer, placeholder: "kobako-token") { "s3cret" }
    end
    sandbox.mount("/m", OwnFile.new) { true }.bind("Host::Twice", ->(&block) { 2.times { block.call } })
  end

  CALLBACKS_SCRIPT = <<~RUBY.freeze
    3.times { File.read("/m/a.txt") }
    Host::Twice.call { 1 }
    #{format(RESCUING_SCRIPT, script: BOUND_HTTPS)}
  RUBY

  # Each callback's sum of the +field+ the spans carry for it.
  def sums(spans, field)
    CALLBACKS.to_h { |name| [name, spans.sum { |span| span.attributes["kobako.#{name.tr(":", ".")}.#{field}"] || 0 }] }
  end

  # How many callbacks of each kind +execution+ recorded. A kind it never
  # asked fails the test, as nothing then judges it.
  def asked_in(execution)
    counts = execution.events.select { |event| event.phase == :entry }.map(&:name).tally.slice(*CALLBACKS)
    missing = CALLBACKS - counts.keys
    flunk("the run never asked #{missing.join(", ")}: check that the script still reaches it") if missing.any?
    counts
  end

  # @behavior OB-155
  def test_short_callbacks_become_a_count_and_a_total_on_the_span_around_them
    execution = asking_sandbox.eval(CALLBACKS_SCRIPT)
    counts = asked_in(execution)
    spans = export(RetimesCallbacks.new(execution, 0.049))

    assert_equal [[], counts, counts.transform_values { |count| (count * 0.049).round(3) }],
                 [spans.map(&:name) & CALLBACKS, sums(spans, "count"),
                  sums(spans, "total").transform_values { |total| total.round(3) }],
                 "callbacks that each took 49 ms must leave no span of their own, and the spans around them must " \
                 "carry how many there were and their seconds as kobako.<name>.count and .total"
  end

  def run_yield(script)
    Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, subscribers: [@run_subscriber])
                   .bind("Host::Once", ->(&block) { block.call }).eval(script)
    @run_subscriber.execution
  end

  def asking_mount(&block)
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, subscribers: [@run_subscriber])
                             .mount("/m", Kobako::Filesystem::Tmpfs.new, access: :read_write, &block)
    catch(:out) { sandbox.eval(format(RESCUING_SCRIPT, script: 'File.write("/m/a.txt", "x")')) }
    @run_subscriber.execution
  end

  # Whether +execution+ recorded a +name+ callback, whether each is a span
  # once exported, and what the spans count of them.
  def exports_of(name, execution)
    exporter.reset
    count = execution.events.count { |event| event.phase == :entry && event.name == name }
    spans = export(execution)
    [count.positive?, spans.count { |span| span.name == name } == count, sums(spans, "count")[name]]
  end

  # @behavior OB-156
  def test_a_callback_that_failed_or_was_slow_stays_a_span
    exports = { raised: exports_of("service:yield", run_yield('begin; Host::Once.call { raise "x" }; rescue; end')),
                refused: exports_of("mount:policy", asking_mount { false }),
                forced: exports_of("mount:policy", asking_mount { throw :out }),
                slow: exports_of("mount:policy", RetimesCallbacks.new(asking_mount { true }, 0.051)) }

    assert_equal exports.transform_values { [true, true, 0] }, exports,
                 "a callback that raised, refused, was left by a throw, or took 51 ms must each stay a span of " \
                 "its own, and no span may count it"
  end

  NESTED_SCRIPT = <<~RUBY
    Host::Twice.call do
      Host::Inner.call
      Addrinfo.getaddrinfo("other.test", 80, nil, :STREAM)
    rescue Socket::ResolutionError
      nil
    end
  RUBY

  # The spans of NESTED_SCRIPT, each yield taking 10 ms, by their names.
  def nested_spans
    sandbox = mock_sandbox(Kobako::Network::Mock.new, sample_rate: 1.0) { |net| net.endpoint "db.test", port: 443 }
              .bind("Host::Twice", ->(&block) { 2.times { block.call } }).bind("Host::Inner", -> { 1 })
    export(RetimesCallbacks.new(sandbox.eval(NESTED_SCRIPT), 0.01)).group_by(&:name)
  end

  # @behavior OB-157
  def test_what_a_short_yields_block_did_stands_under_the_call_that_yielded
    (outer,), inner = nested_spans.fetch_values("Host::Twice/call", "Host::Inner/call")
    refusals = outer.events.to_a.map { |event| [event.name, event.attributes["kobako.count"]] }

    assert_equal [[outer.span_id] * 2, [["net:deny_access", 2]], 2],
                 [inner.map(&:parent_span_id), refusals, outer.attributes["kobako.service.yield.count"]],
                 "a Service call and a refused lookup in the block of two short yields must stand under the span " \
                 "of the call that yielded, the refusals alike as one event counting 2"
  end
end
