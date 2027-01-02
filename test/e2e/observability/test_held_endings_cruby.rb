# frozen_string_literal: true

require "test_helper"

# E2E — every order in which a Service, the +ensure+ of the Service yielding
# to it, a file closing, and a subscriber can each leave one run, compared
# with CRuby running the same four through nested +ensure+s. A child process
# runs them, as a jump that loses its target crashes the process.
class TestObservabilityHeldEndingsCruby < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  CHILD = <<~RUBY
    require "kobako"
    PLACES = %i[service ensure close subscriber].freeze
    ENDINGS = {
      none: ->(_place) {},
      interrupt: ->(place) { raise Interrupt, place.to_s },
      throw: ->(place) { throw place, place },
      kill: ->(_place) { Thread.current.kill }
    }.freeze
    Stat = Data.define(:directory?, :size, :ino)
    Emits = Struct.new(:ending) { def emit(*) = ending.call }
    OpensFile = Struct.new(:ending) do
      def stat(path) = path.empty? ? Stat.new(true, 0, 1) : Stat.new(false, 0, 2)
      def open(*) = Struct.new(:ending) { def close = ending.call }.new(ending)
    end

    def run_in_sandbox(service, ensure_clause, close, subscriber)
      each = lambda do |&block|
        block.call
      ensure
        ensure_clause.call
      end
      Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym, sample_rate: 1.0,
                          subscribers: [Emits.new(subscriber)])
                     .mount("/m", OpensFile.new(close)).bind("Host::Each", each).bind("Host::Stop", service)
                     .eval("$file = File.open('/m/a'); Host::Each.call { Host::Stop.call }; :answered").value
    end

    def run_in_ruby(service, ensure_clause, close, subscriber)
      begin
        begin
          begin
            service.call
          ensure
            ensure_clause.call
          end
        ensure
          close.call
        end
      ensure
        subscriber.call
      end
      :answered
    end

    # What +run+ leaves its caller with, each throw caught by a catch of its own.
    def outcome_of(run, endings)
      catches = PLACES.reduce(-> { method(run).call(*endings) }) { |inner, place| -> { catch(place) { inner.call } } }
      outcome = :killed
      Thread.new do
        outcome = catches.call
      rescue Exception => e
        outcome = [e.class, e.message]
      end.join
      outcome
    end

    orders = ENDINGS.keys.repeated_permutation(PLACES.size).to_a
    outcomes = orders.to_h do |names|
      endings = names.zip(PLACES).map { |name, place| -> { ENDINGS[name].call(place); nil } }
      [names, %i[run_in_sandbox run_in_ruby].map { |run| outcome_of(run, endings) }]
    end
    puts "\#{outcomes.size} orders, \#{outcomes.values.map(&:last).uniq.size} outcomes"
    outcomes.each do |names, (in_sandbox, in_ruby)|
      puts "\#{PLACES.zip(names).to_h}: \#{in_sandbox}, not \#{in_ruby}" if in_sandbox != in_ruby
    end
  RUBY

  %i[hold release].each do |gvl|
    # @behavior OB-137
    define_method(:"test_a_run_left_several_times_ends_as_ruby_ends_nested_ensures_under_#{gvl}") do
      assert_equal "256 orders, 10 outcomes\n", run_ruby(CHILD, gvl.to_s),
                   "under gvl: :#{gvl}, a run a Service, its yielding Service's ensure, a file's close, and a " \
                   "subscriber each leave by an Interrupt, a throw, or a kill must end as CRuby ends the same " \
                   "four in nested ensures, whichever of them do"
    end
  end
end
