# frozen_string_literal: true

require "test_helper"

# E2E — a service's +throw+ reaching the host app's +catch+ through the real
# guest binary, past Ruby code the run calls on its way out.
#
# A +throw+ that loses its target crashes the process, so the run is a child
# process and a crash fails through its status.
class TestE2EServiceThrow < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  CHILD = <<~RUBY
    require "kobako"
    Stat = Data.define(:directory, :size, :ino) { def directory? = directory }
    $closed = 0
    file = Class.new do
      def pread(length, offset) = "hello".byteslice(offset, length)
      def size = 5
      def close = (catch(:inner) { throw :inner }; $closed += 1)
    end
    filesystem = Class.new do
      define_method(:open) { |_path, _flags| file.new }
      def stat(path) = path.empty? ? Stat.new(true, 0, 1) : Stat.new(false, 5, 2)
    end
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym)
                             .mount("/data", filesystem.new, access: :read)
    sandbox.bind("Host::Throw", -> { throw :out, 42 })
    caught = catch(:out) { sandbox.eval('f = File.open("/data/note.txt"); f.read(1); Host::Throw.call'); :not_thrown }
    print caught, " closed=", $closed
  RUBY

  THROW_OUT_OF_A_YIELD = <<~RUBY
    require "kobako"
    $ensured = 0
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym)
    each = lambda do |&block|
      block.call
    ensure
      $ensured += 1
    end
    sandbox.bind("Host::Each", each)
    sandbox.bind("Host::Throw", -> { throw :out, 42 })
    caught = catch(:out) { sandbox.eval("Host::Each.call { Host::Throw.call }"); :not_thrown }
    print caught, " ensured=", $ensured
  RUBY

  RESCUING_SCRIPT = <<~RUBY
    require "kobako"
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym)
    each = lambda do |&block|
      block.call
    rescue Exception => e
      $rescued = e.class
    end
    sandbox.bind("Host::Each", each)
    sandbox.bind("Host::Interrupt", -> { raise Interrupt })
    begin
      sandbox.eval("Host::Each.call { Host::Interrupt.call }")
    rescue Exception => e
      print $rescued, " ", e.class, " ", e.message
    end
  RUBY

  REFUSED_THEN_RESCUING_SCRIPT = <<~RUBY
    require "kobako"
    script = ["a = []", "begin; loop { a << ('x' * 500_000) }; rescue NoMemoryError; end", "a = nil",
              "Host::Each.call { Host::Interrupt.call }"].join("; ")
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: ARGV[0].to_sym, memory_limit: 4 << 20)
    each = lambda do |&block|
      block.call
    rescue Exception
      nil
    end
    sandbox.bind("Host::Each", each)
    sandbox.bind("Host::Interrupt", -> { raise Interrupt })
    begin
      sandbox.eval(script)
    rescue Exception => e
      print e.class, " ", e.message
    end
  RUBY

  %i[hold release].each do |gvl|
    # @behavior S-311
    define_method(:"test_a_run_its_host_ends_keeps_the_hosts_reason_past_a_refused_growth_under_#{gvl}") do
      assert_equal "Kobako::TrapError Sandbox#eval failed: the host abandoned the invocation",
                   run_ruby(REFUSED_THEN_RESCUING_SCRIPT, gvl.to_s),
                   "a guest past a rescued refused growth whose yielding Service rescues an Interrupt must make " \
                   "Sandbox#eval with gvl: :#{gvl} raise Kobako::TrapError for the abandonment, not MemoryLimitError"
    end

    # @behavior S-305
    define_method(:"test_a_service_rescuing_an_interrupt_through_its_yield_keeps_it_under_#{gvl}") do
      assert_equal "Interrupt Kobako::TrapError Sandbox#eval failed: the host abandoned the invocation",
                   run_ruby(RESCUING_SCRIPT, gvl.to_s),
                   "a Service rescuing Exception around a yield whose block calls a Service raising Interrupt " \
                   "must rescue the Interrupt, while Sandbox#eval with gvl: :#{gvl} still raises " \
                   "Kobako::TrapError saying only that the host abandoned the invocation"
    end

    # @behavior S-304
    define_method(:"test_a_throw_from_a_service_a_guest_block_calls_reaches_its_catch_under_#{gvl}") do
      assert_equal "42 ensured=1", run_ruby(THROW_OUT_OF_A_YIELD, gvl.to_s),
                   "a Service's throw :out, 42, called from the guest's block that another Service yields " \
                   "to, must reach the Host App's catch(:out) around Sandbox#eval with gvl: :#{gvl}, " \
                   "running the yielding Service's ensure once"
    end

    # @behavior S-221
    define_method(:"test_a_services_throw_reaches_its_catch_past_a_close_that_catches_its_own_under_#{gvl}") do
      assert_equal "42 closed=1", run_ruby(CHILD, gvl.to_s),
                   "a Service's throw :out, 42 must reach the Host App's catch(:out) around Sandbox#eval with " \
                   "gvl: :#{gvl}, while the guest's open file on a Ruby Filesystem whose close runs its own " \
                   "catch and throw is closed once"
    end
  end
end
