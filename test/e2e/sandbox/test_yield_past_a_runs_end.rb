# frozen_string_literal: true

require "test_helper"

# E2E — a Service whose first yield ended the run and whose +ensure+ yields
# again, through the real guest binary. The run is a child process, as a jump
# that loses its target crashes the process.
class TestE2EYieldPastARunsEnd < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  CHILD = <<~RUBY
    require "kobako"
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym)
    each = lambda do |&block|
      block.call(1)
    ensure
      block.call(2)
    end
    ending = { "raise" => -> { raise Interrupt, "stop" }, "throw" => -> { throw :out },
               "kill" => -> { Thread.current.kill } }.fetch(ARGV[1])
    sandbox.bind("Host::Each", each).bind("Host::End", ending)
    Thread.new do
      catch(:out) { sandbox.eval("Host::Each.call { |nth| Host::End.call if nth == 1 }") }
      print "ran past"
    rescue Exception => e
      print e.class, " ", e.message
    end.join
  RUBY

  TRAP = "Kobako::TrapError Sandbox#eval failed: the host abandoned the invocation"

  %i[hold release].each do |gvl|
    { "raise" => "Interrupt stop", "kill" => TRAP, "throw" => TRAP }.each do |ending, raised|
      # @behavior S-349
      define_method(:"test_a_service_yielding_again_after_a_#{ending}_under_#{gvl}") do
        assert_equal raised, run_ruby(CHILD, gvl.to_s, ending),
                     "a Service whose first yield a #{ending} ends, yielding again in its ensure, must leave " \
                     "Sandbox#eval with gvl: :#{gvl} raising: #{raised}"
      end
    end
  end
end
