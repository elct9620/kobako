# frozen_string_literal: true

require "test_helper"

# E2E — a run the Host App ends from a Service, by raising an exception that
# is not a StandardError or by throwing, still reaches the subscribers before
# what ended it is raised again. Each scenario runs as a child process under
# both GVL modes: a throw that loses its target crashes the process, so a
# crash fails through the child's status.
class TestObservabilityHeldEndings < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  PRELUDE = <<~RUBY
    require "kobako"
    class KeepsRecords
      attr_reader :emits
      def initialize = @emits = []
      def emit(execution, error) = @emits << [execution, error]
    end
    class RaisesOnEmit
      def emit(*) = raise(ArgumentError, "subscriber failed")
    end
    class RunsAnotherSandbox
      attr_reader :value
      def emit(*) = @value = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM")).eval("6 * 7").value
    end
    def sandbox(subscriber)
      Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym, sample_rate: 1.0,
                          subscribers: [subscriber])
    end
    def stopped(subscriber)
      box = sandbox(subscriber).bind("Host::Stop", -> { raise Interrupt })
      box.eval("Host::Stop.call")
    rescue Interrupt => e
      e
    end
    def thrown(subscriber)
      box = sandbox(subscriber).bind("Host::Throw", -> { throw :out, 42 })
      catch(:out) { box.eval("Host::Throw.call"); :not_thrown }
    end
    def exit_of(keeper, name)
      events = keeper.emits[0][0].events
      entry = events.find { |event| event.name == name && event.phase == :entry }
      events.find { |event| event.phase == :exit && event.id == entry.id }.payload
    end
  RUBY

  # Each scenario: what the child prints, what it must print, and the promise
  # that output keeps.
  SCENARIOS = {
    # @behavior OB-019
    "an_exception_the_host_app_raises_in_a_run_reaches_the_subscribers" => [
      "rescued = stopped(subscriber = KeepsRecords.new); print subscriber.emits.map { |emit| emit[1].equal?(rescued) }",
      "[true]",
      "a Service raising Interrupt must reach the subscriber with that Interrupt, the one the caller rescues"
    ],
    # @behavior OB-085
    "a_service_that_ends_the_run_closes_its_call_with_what_ended_it" => [
      'stopped(raised = KeepsRecords.new); thrown(threw = KeepsRecords.new)
       print exit_of(raised, "service:call")[:exception]&.first, " ",
             exit_of(threw, "service:call") == { forced: true }',
      "Interrupt true",
      "a Service raising Interrupt must close its service:call span with Interrupt as the exception, and " \
      "one throwing must close it as forced"
    ],
    # @behavior OB-107
    "a_service_that_ends_the_run_closes_the_sandbox_guest_span_as_forced" => [
      'stopped(keeper = KeepsRecords.new)
       print exit_of(keeper, "sandbox:invocation")[:exception]&.first, " ",
             exit_of(keeper, "service:call")[:exception]&.first, " ",
             exit_of(keeper, "sandbox:guest") == { forced: true }',
      "Interrupt Interrupt true",
      "a Service raising Interrupt must close sandbox:invocation and service:call with Interrupt, and " \
      "sandbox:guest as forced with no exception"
    ],
    # @behavior OB-089
    "a_service_a_guest_block_calls_that_ends_the_run_closes_the_yielding_call_with_what_ended_it" => [
      'keeper = KeepsRecords.new
       box = sandbox(keeper).bind("Host::Each", ->(&block) { block.call }).bind("Host::Stop", -> { raise Interrupt })
       begin; box.eval("Host::Each.call { Host::Stop.call }"); rescue Interrupt; end
       events = keeper.emits[0][0].events
       each = events.find { |event| event.name == "service:call" && event.payload[:target] == "Host::Each" }
       print events.find { |event| event.phase == :exit && event.id == each.id }.payload[:exception]&.first',
      "Interrupt",
      "a Service the guest's block calls raising Interrupt must close Host::Each's service:call span, the " \
      "Service yielding to that block, with Interrupt as the exception"
    ],
    # @behavior OB-020
    "a_subscriber_failing_after_a_host_app_exception_is_its_cause" => [
      'rescued = stopped(RaisesOnEmit.new); print rescued.class, " ", rescued.cause&.message',
      "Interrupt subscriber failed",
      "a subscriber raising after a Service's Interrupt must leave the Interrupt raised, its cause the subscriber's"
    ],
    # @behavior OB-021
    "a_throw_out_of_a_run_reaches_its_catch_after_the_subscribers_ran" => [
      'keeper = KeepsRecords.new; caught = thrown(keeper); execution, error = keeper.emits[0]
       print caught, " ", error.nil?, " ", execution.events.last.payload == { aborted: "throw" }',
      "42 true true",
      "a Service's throw :out, 42 must reach catch(:out) after the subscriber got nil and aborted: \"throw\""
    ],
    # @behavior OB-022
    "a_subscriber_failing_during_a_throw_leaves_a_warning" => [
      '$stderr.reopen($stdout); print " caught=", thrown(RaisesOnEmit.new)',
      "kobako: a subscriber raised while the run was left without an exception: " \
      "ArgumentError: subscriber failed\n caught=42",
      "a subscriber raising during a Service's throw must leave a warning, and the throw must reach its catch"
    ],
    # @behavior OB-023
    "a_run_inside_a_subscriber_leaves_the_outer_exception_to_the_outer_run" => [
      'nested = RunsAnotherSandbox.new; rescued = stopped(nested); print nested.value, " ", rescued.class',
      "42 Interrupt",
      "a subscriber's own Sandbox run during a Service's Interrupt must succeed, and the caller rescue the Interrupt"
    ]
  }.freeze

  SCENARIOS.each do |name, (script, expected, promise)|
    %i[hold release].each do |gvl|
      define_method(:"test_#{name}_under_#{gvl}") do
        assert_equal expected, run_ruby("#{PRELUDE}#{script}", gvl.to_s), "under gvl: :#{gvl}, #{promise}"
      end
    end
  end
end
