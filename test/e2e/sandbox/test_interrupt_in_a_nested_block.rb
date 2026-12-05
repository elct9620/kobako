# frozen_string_literal: true

require "test_helper"

# E2E — what the Host App raises or throws while another Sandbox's Service
# calls the outer guest's block. A raise or throw skipping the native frames
# of a run aborts the process, so each run is a child process.
class TestE2EInterruptInANestedBlock < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  # The block says it runs and spins until the Interrupt is raised, so the
  # Interrupt always lands between Host::Ping calls rather than inside one;
  # then it calls Host::Ping until it stops. The timeout only bounds a guest
  # that never stops.
  INTERRUPT_CHILD = <<~RUBY
    require "kobako"
    require "tmpdir"
    main = Thread.current
    entered = Queue.new
    pings = 0
    gate = Dir.mktmpdir
    inner = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym, timeout: 5)
    outer = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym, timeout: 5)
                           .mount("/gate", Kobako::Filesystem::Bind.new(gate), access: :read_write)
    outer.bind("Host::Each", lambda do |&block|
      inner.bind("Host::Call", -> { block.call })
      inner.eval("Host::Call.call")
    end)
    outer.bind("Host::Ping", -> { pings += 1 })
    outer.bind("Host::Entered", -> { entered << true })
    raised_at = nil
    raiser = Thread.new do
      entered.pop
      main.raise(Interrupt)
      raised_at = pings
      File.write(File.join(gate, "go"), "1")
    end
    begin
      outer.eval('Host::Each.call { Host::Entered.call; nil until File.exist?("/gate/go"); loop { Host::Ping.call } }')
    rescue Exception => e
      raiser.join
      print e.class, " ", pings - raised_at <= 1
    end
  RUBY

  THROW_CHILD = <<~RUBY
    require "kobako"
    inner = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym)
    outer = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym)
    outer.bind("Host::Each", lambda do |&block|
      inner.bind("Host::Call", -> { block.call })
      inner.eval("Host::Call.call").value
    end)
    outer.bind("Host::Throw", -> { throw :out, 42 })
    caught = catch(:out) { outer.eval("Host::Each.call { Host::Throw.call; 1 }"); :not_thrown }
    print caught, " ", outer.eval("1 + 1").value
  RUBY

  %i[hold release].each do |gvl|
    # @behavior S-308
    define_method(:"test_an_interrupt_while_another_runs_service_calls_a_guest_block_stops_that_block_under_#{gvl}") do
      assert_equal "Interrupt true", run_ruby(INTERRUPT_CHILD, gvl.to_s),
                   "under gvl: :#{gvl}, an Interrupt raised into the Thread while another Sandbox's Service " \
                   "calls the outer guest's block must stop that guest at its next Host::Ping and raise from " \
                   "the outer Sandbox#eval"
    end

    # @behavior S-309
    define_method(:"test_a_throw_from_a_guest_block_another_runs_service_calls_reaches_its_catch_under_#{gvl}") do
      assert_equal "42 2", run_ruby(THROW_CHILD, gvl.to_s),
                   "under gvl: :#{gvl}, a Service's throw :out, 42, called from the outer guest's block that " \
                   "another Sandbox's Service calls, must reach catch(:out) around the outer Sandbox#eval, " \
                   "and the outer Sandbox's next run answer"
    end
  end
end
