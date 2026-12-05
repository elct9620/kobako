# frozen_string_literal: true

require "test_helper"

# E2E — an Interrupt raised into the Thread while another Sandbox's Service
# calls the outer guest's block. The block's guest calls Host::Ping in a loop,
# so it stops only once its own run holds the Interrupt; the run's timeout
# bounds a guest that never stops. A raise skipping the native frames of a run
# aborts the process, so the run is a child process.
class TestE2EInterruptInANestedBlock < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  CHILD = <<~RUBY
    require "kobako"
    main = Thread.current
    entered = Queue.new
    pings = 0
    inner = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym, timeout: 5)
    outer = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym, timeout: 5)
    outer.bind("Host::Each", lambda do |&block|
      inner.bind("Host::Call", -> { block.call })
      inner.eval("Host::Call.call")
    end)
    outer.bind("Host::Ping", -> { entered << true if (pings += 1) == 1 })
    raised_at = nil
    Thread.new { entered.pop; main.raise(Interrupt); raised_at = pings }
    begin
      outer.eval("Host::Each.call { loop { Host::Ping.call } }")
    rescue Exception => e
      print e.class, " ", pings - raised_at <= 1
    end
  RUBY

  %i[hold release].each do |gvl|
    # @behavior S-308
    define_method(:"test_an_interrupt_while_another_runs_service_calls_a_guest_block_stops_that_block_under_#{gvl}") do
      assert_equal "Interrupt true", run_ruby(CHILD, gvl.to_s),
                   "under gvl: :#{gvl}, an Interrupt raised into the Thread while another Sandbox's Service " \
                   "calls the outer guest's block looping on Host::Ping must stop that guest at its next " \
                   "Host::Ping and raise from the outer Sandbox#eval"
    end
  end
end
