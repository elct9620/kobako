# frozen_string_literal: true

require "test_helper"

# E2E — a run a Service ended by an exception or a throw, then left by a later
# one before the first was raised again. Each scenario runs as a child process
# under both GVL modes: a throw that loses its target crashes the process, so
# a crash fails through the child's status.
class TestObservabilityHeldEndingsReplaced < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  PRELUDE = <<~RUBY
    require "kobako"
    # Does what its block says each time a run reaches it.
    class Emits
      def initialize(&block) = @block = block
      def emit(*) = @block.call
    end
    # An exception whose message is interrupted the +nth+ time it is read.
    class Slow < Exception
      def initialize(nth) = (@reads = nth) && super()
      def message = (@reads -= 1).zero? ? raise(Interrupt, "late") : "slow"
    end
    def end_by(ending, &emit)
      Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym, sample_rate: 1.0,
                          subscribers: [Emits.new(&emit)]).bind("Host::Stop", ending).eval("Host::Stop.call")
    end
    # Raises an Interrupt of class +late+ as the run closes the file it left
    # open, after a Service ended the run by +ending+.
    def end_by_then_close(ending, late, &emit)
      stat = Data.define(:directory?, :size, :ino)
      file = Class.new { define_method(:close) { raise late, "late" } }
      filesystem = Class.new do
        define_method(:stat) { |path| path.empty? ? stat.new(true, 0, 1) : stat.new(false, 3, 2) }
        define_method(:open) { |_path, _flags| file.new }
      end
      Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym, sample_rate: 1.0,
                          subscribers: [Emits.new(&emit)])
                     .mount("/m", filesystem.new).bind("Host::Stop", ending)
                     .eval("$f = File.open('/m/a'); Host::Stop.call")
    end
    # An exception whose message cannot be read.
    class Unreadable < Interrupt
      def message = raise("no message")
    end
    # A class whose name waits for a kill, and whose message rescues.
    class Killed < RuntimeError
      def self.name = ($named = true) && sleep
      def message = (Integer("x") rescue "rescued")
    end
    def raised_by
      yield
    rescue Exception => e
      e
    end
    def raised(&) = raised_by(&).then { |error| [error.class, error.message] }
  RUBY

  SCENARIOS = {
    "a_subscriber_throwing_after_an_exception_reaches_its_catch" => [
      "print catch(:out) { end_by(-> { raise Interrupt }) { throw :out, 42 } }",
      "42", "a subscriber's throw after a Service's Interrupt must reach its catch"
    ],
    "a_subscriber_throwing_after_a_throw_reaches_its_own_catch" => [
      "print catch(:out) { catch(:first) { end_by(-> { throw :first }) { throw :out, 42 } }; :ran_past }",
      "42", "a subscriber's throw after a Service's throw must reach its own catch, past the first one's"
    ],
    "a_subscriber_interrupted_after_a_throw_raises_the_interrupt" => [
      'print raised { catch(:first) { end_by(-> { throw :first }) { raise Interrupt, "late" } } }.inspect',
      '[Interrupt, "late"]', "a subscriber's Interrupt after a Service's throw must reach the caller"
    ],
    "a_thread_killed_in_a_subscriber_after_a_throw_ends" => [
      "ran_past = false
       Thread.new { catch(:first) { end_by(-> { throw :first }) { Thread.current.kill } }; ran_past = true }.join
       print ran_past",
      "false", "a Thread killed in a subscriber after a Service's throw must run nothing past the catch"
    ],
    "an_interrupt_after_a_throw_is_raised_though_a_subscriber_fails" => [
      'print raised { catch(:first) { end_by_then_close(-> { throw :first }, Interrupt) { raise "down" } } }.inspect',
      '[Interrupt, "late"]',
      "an Interrupt raised as a file closes after a Service's throw must reach the caller, though a subscriber raises"
    ],
    "an_interrupt_after_a_throw_is_raised_though_its_message_cannot_be_read" => [
      "late = raised_by { catch(:first) { end_by_then_close(-> { throw :first }, Unreadable) {} } }; print late.class",
      "Unreadable", "an Interrupt whose message raises must take the place of a Service's throw"
    ],
    "a_thread_killed_as_a_class_is_named_ends_though_the_message_rescues" => [
      "ran = []
       sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch('KOBAKO_WASM'), gvl: ARGV[0].to_sym)
       sandbox.bind('Host::Stop', -> { raise Killed })
       thread = Thread.new do
         sandbox.eval('Host::Stop.call')
         ran << :past
       ensure
         ran << :ensure
       end
       Thread.pass until $named && thread.stop?
       thread.kill.join
       print ran",
      "[:ensure]", "a Thread killed as a Service's exception is named must end, though the exception's message rescues"
    ],
    "an_interrupt_landing_as_a_message_is_read_reaches_the_caller" => [
      "print [1, 2].map { |nth| raised { end_by(-> { raise Slow.new(nth) }) {} } }.inspect",
      '[[Interrupt, "late"], [Interrupt, "late"]]',
      "an Interrupt landing as the message of a Service's exception is read, for its call's span or the " \
      "run's, must reach the caller"
    ]
  }.freeze

  SCENARIOS.each do |name, (script, expected, promise)|
    %i[hold release].each do |gvl|
      # @behavior OB-137
      define_method(:"test_#{name}_under_#{gvl}") do
        assert_equal expected, run_ruby("#{PRELUDE}#{script}", gvl.to_s), "under gvl: :#{gvl}, #{promise}"
      end
    end
  end
end
