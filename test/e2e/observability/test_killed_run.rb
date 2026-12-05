# frozen_string_literal: true

require "test_helper"

# E2E — a kill of the Thread running a run still reaches the subscribers,
# under both GVL modes. The run is a child process, so a kill that took the
# process down fails through its status.
class TestObservabilityKilledRun < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  KILLED = <<~RUBY
    require "kobako"
    emits = []
    keeper = Object.new
    keeper.define_singleton_method(:emit) { |execution, error| emits << [execution, error] }
    started = Queue.new
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym, sample_rate: 1.0,
                                  subscribers: [keeper])
                             .bind("Host::Started", -> { started << true })
    runner = Thread.new { sandbox.eval("Host::Started.call; loop {}") }
    started.pop
    runner.kill.join
    execution, error = emits[0]
    print emits.size, " ", error.nil?, " ", execution.events.last.payload.map { |key, value| "\#{key}=\#{value}" }.join(",")
  RUBY

  %i[hold release].each do |gvl|
    # @behavior OB-109
    define_method(:"test_a_kill_of_the_thread_running_a_run_reaches_the_subscribers_under_#{gvl}") do
      assert_equal "1 true aborted=fatal", run_ruby(KILLED, gvl.to_s),
                   "a kill of the Thread running Sandbox#eval with gvl: :#{gvl}, whose guest computes without " \
                   "end, must hand the subscriber nil and a root exit marked aborted: \"fatal\""
    end
  end
end
