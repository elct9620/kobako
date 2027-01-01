# frozen_string_literal: true

require "test_helper"
require "support/sampled_subscribers"

# E2E — who a sampled run's trace reaches once the run ends, through the
# real Guest Binary. The process-wide sample rate is process state with no
# way back to unset, so each scenario that sets it runs in a child process; a
# subscriber added to the process list is removed once its scenario ends.
class TestObservabilitySubscribers < Minitest::Test
  include E2eGuestHelper
  include ChildProcess
  include SampledSubscribers

  # Run the block with +subscriber+ on the process list, then remove it.
  def with_subscriber(subscriber)
    yield Kobako.subscribe(subscriber)
  ensure
    Kobako.unsubscribe(subscriber)
  end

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
      error = begin Kobako.sample_rate = 1.5; rescue ArgumentError => e then e.class end
      print error, " ", Kobako.sample_rate
    RUBY

    assert_equal "ArgumentError 0.5", run_ruby(script),
                 "Kobako.sample_rate = 1.5 must raise ArgumentError and leave the earlier rate of 0.5 in place"
  end

  # @behavior OB-013
  def test_a_subscriber_receives_each_sampled_run_once_it_ends
    with_subscriber(KeepsRecords.new) do |keeper|
      execution = Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0).eval("1")

      assert_equal [[execution, nil]], keeper.emits,
                   "a subscriber Kobako.subscribe added must have emit called once for one #eval, with the " \
                   "Execution #eval returned and nil"
    end
  end

  # @behavior OB-014
  def test_a_subscriber_hears_nothing_of_a_run_left_out_of_the_sample
    with_subscriber(KeepsRecords.new) do |keeper|
      Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 0).eval("1")

      assert_empty keeper.emits, "a subscriber must not have emit called for a run on a Sandbox with sample_rate: 0"
    end
  end

  # @behavior OB-015
  def test_a_sandboxs_subscribers_replace_the_process_list
    with_subscriber(KeepsRecords.new) do |process|
      own = KeepsRecords.new
      sandbox(own).eval("1")

      assert_equal [0, 1], [process.emits.size, own.emits.size],
                   "a Sandbox built with subscribers: [own] must hand its run to own alone, not to Kobako.subscribe's"
    end
  end

  # @behavior OB-083
  def test_a_subscriber_the_host_app_removes_hears_no_later_run
    keeper = Kobako.subscribe(KeepsRecords.new)
    result = Kobako.unsubscribe(keeper)
    Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0).eval("1")

    assert_equal [keeper, [], nil], [result, keeper.emits, Kobako.unsubscribe(keeper)],
                 "Kobako.unsubscribe must return the subscriber Kobako.subscribe added, leave its emit uncalled " \
                 "for a later #eval, and return nil when handed it again"
  ensure
    Kobako.unsubscribe(keeper)
  end

  # @behavior OB-091
  def test_a_subscriber_class_the_host_app_removes_takes_every_subscriber_of_it
    subscribers = [Kobako.subscribe(KeepsRecords.new), Kobako.subscribe(KeepsRecords.new)]
    result = Kobako.unsubscribe(KeepsRecords)
    Kobako::Sandbox.new(wasm_path: REAL_WASM, sample_rate: 1.0).eval("1")

    assert_equal [KeepsRecords, [[], []]], [result, subscribers.map(&:emits)],
                 "Kobako.unsubscribe handed the class of two subscribers Kobako.subscribe added must return that " \
                 "class and leave both subscribers' emit uncalled for a later #eval"
  ensure
    subscribers&.each { |subscriber| Kobako.unsubscribe(subscriber) }
  end

  # @behavior OB-016
  def test_a_failed_run_hands_its_error_to_the_subscribers
    keeper = KeepsRecords.new
    error = assert_raises(Kobako::SandboxError) { sandbox(keeper).eval('raise "boom"') }

    assert_equal [[error.execution, error]], keeper.emits,
                 "a subscriber must receive the SandboxError #eval raises, with that error's Execution"
  end

  # @behavior OB-017
  def test_a_run_that_never_started_reaches_no_subscriber
    keeper = KeepsRecords.new
    backend = Kobako::Extension::Backend.new(path: "Storage", provider: -> { raise "backend unavailable" })
    sandbox = sandbox(keeper).install(Kobako::Extension.new(name: :Storage, source: "", backend:))

    assert_raises(RuntimeError) { sandbox.eval("1") }
    assert_empty keeper.emits, "a run whose Extension backend raised before the guest ran must reach no subscriber"
  end

  # @behavior OB-119
  def test_a_subscriber_answering_capture_context_gets_back_what_it_captured_as_the_run_started
    keeper = CapturesThreadName.new
    caller = Thread.new do
      Thread.current.name = "caller"
      sandbox(keeper).open("-e", "1", in: :null, out: :capture, err: :capture).last
    end
    waiter = caller.value
    assert waiter.join(Handshake::MAX_WAIT), "the process never ended within #{Handshake::MAX_WAIT} s"

    assert_equal ["caller"], keeper.contexts,
                 "a subscriber whose capture_context answers its Thread's name must receive caller as emit's " \
                 "context: for a Sandbox#open started on a Thread named caller, though the process ended elsewhere"
  end
end
