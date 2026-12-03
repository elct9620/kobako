# frozen_string_literal: true

require "test_helper"

# E2E — who a sampled run's record reaches once the run ends, through the
# real Guest Binary. The process-wide sample rate and subscriber list are
# process state, so each scenario that sets one runs in a child process and
# leaves the rest of the suite's runs as they were.
class TestObservabilitySubscribers < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  # A subscriber that keeps every record handed to it.
  class Keeper
    attr_reader :emits

    def initialize = @emits = []

    def emit(execution, error) = @emits << [execution, error]
  end

  # A subscriber that raises on every record handed to it.
  class Raiser
    def emit(*) = raise(ArgumentError, "subscriber failed")
  end

  def sandbox(*subscribers, **) = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0, subscribers:, **)

  KEEPER = <<~RUBY
    require "kobako"
    class Keeper
      attr_reader :count
      def initialize = @count = 0
      def emit(_execution, _error) = @count += 1
    end
  RUBY

  # @behavior OB-005
  def test_a_sandbox_sample_rate_replaces_the_process_default
    script = <<~RUBY
      require "kobako"
      Kobako.sample_rate = 0
      print Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), sample_rate: 1.0).eval("1").events.nil?
    RUBY

    assert_equal "false", run_ruby(script),
                 "a Sandbox built with sample_rate: 1.0 must record its runs while Kobako.sample_rate is 0"
  end

  # @behavior OB-006
  def test_a_process_sample_rate_outside_zero_to_one_is_refused
    script = <<~RUBY
      require "kobako"
      Kobako.sample_rate = 0.5
      refused = begin Kobako.sample_rate = 1.5; rescue ArgumentError => e then e.class end
      print refused, " ", Kobako.sample_rate
    RUBY

    assert_equal "ArgumentError 0.5", run_ruby(script),
                 "Kobako.sample_rate = 1.5 must raise ArgumentError and leave the earlier rate of 0.5 in place"
  end

  # @behavior OB-013
  def test_a_subscriber_receives_each_sampled_run_once_it_ends
    script = <<~RUBY
      require "kobako"
      emits = []
      Kobako.subscribe(Object.new.tap { |keeper| keeper.define_singleton_method(:emit) { |*given| emits << given } })
      execution = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM")).eval("1")
      print emits.size, " ", emits.first.first.equal?(execution), " ", emits.first.last.inspect
    RUBY

    assert_equal "1 true nil", run_ruby(script),
                 "a subscriber Kobako.subscribe added must have emit called once for one #eval at the default " \
                 "rate, with the Execution #eval returned and nil"
  end

  # @behavior OB-014
  def test_a_subscriber_hears_nothing_of_a_run_left_out_of_the_sample
    script = <<~RUBY
      #{KEEPER}
      keeper = Kobako.subscribe(Keeper.new)
      Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), sample_rate: 0).eval("1")
      print keeper.count
    RUBY

    assert_equal "0", run_ruby(script),
                 "a subscriber must not have emit called for a run on a Sandbox with sample_rate: 0"
  end

  # @behavior OB-015
  def test_a_sandboxs_subscribers_replace_the_process_list
    script = <<~RUBY
      #{KEEPER}
      process = Kobako.subscribe(Keeper.new)
      own = Keeper.new
      Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), subscribers: [own]).eval("1")
      print process.count, own.count
    RUBY

    assert_equal "01", run_ruby(script),
                 "a Sandbox built with subscribers: [own] must hand its run to own alone, not to Kobako.subscribe's"
  end

  # @behavior OB-016
  def test_a_failed_run_hands_its_error_to_the_subscribers
    keeper = Keeper.new
    error = assert_raises(Kobako::SandboxError) { sandbox(keeper).eval('raise "boom"') }

    assert_equal [[error.execution, error]], keeper.emits,
                 "a subscriber must receive the SandboxError #eval raises, with that error's Execution"
  end

  # @behavior OB-017
  def test_a_run_that_never_started_reaches_no_subscriber
    keeper = Keeper.new
    backend = Kobako::Extension::Backend.new(path: "Storage", provider: -> { raise "backend unavailable" })
    sandbox = sandbox(keeper).install(Kobako::Extension.new(name: :Storage, source: "", backend: backend))

    assert_raises(RuntimeError) { sandbox.eval("1") }
    assert_empty keeper.emits, "a run whose Extension backend raised before the guest ran must reach no subscriber"
  end
end
