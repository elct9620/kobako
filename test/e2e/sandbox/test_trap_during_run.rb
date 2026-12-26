# frozen_string_literal: true

require "test_helper"

# E2E — a main-thread trap handler that raises, landing as the guest
# computes. The guest stands on a thread of its own, so the handler runs on
# the caller, which holds what it raises before the next callback starts and
# raises it once the run ends. A trap handler is the process's one, so each
# case runs in a child; another process sends the signal, so it arrives while
# a run keeping the GVL holds it. The guest says through a Bind gate that it
# computes and spins until the handler opens the gate, so the signal always
# lands as it computes, before the callback.
class TestE2ETrapDuringRun < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  # Prints what the run raised, whether the callback saw the handler's
  # exception, and what the next run answers.
  CHILD = <<~RUBY
    require "kobako"
    require "tmpdir"
    gvl, callback = ARGV.map(&:to_sym)
    seen = []
    gate = Dir.mktmpdir
    tmpfs = Kobako::Filesystem::Tmpfs.new
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl:)
                             .mount("/gate", Kobako::Filesystem::Bind.new(gate), access: :read_write)
    sandbox.bind("Host::Pass", lambda do |value|
      value
    rescue StandardError => e
      seen << e.message
      value
    end)
    sandbox.mount("/data", tmpfs, access: :read_write) do |_path, _access|
      true
    rescue StandardError => e
      seen << e.message
      true
    end
    trap("USR1") { File.write(File.join(gate, "go"), "1"); raise "trapped" }
    touch = callback == :mount ? 'File.write("/data/x", "1")' : "Host::Pass.call(1)"
    Process.detach(spawn("until [ -e \#{gate}/computing ]; do sleep 0.01; done; kill -USR1 \#{Process.pid}"))
    raised = begin
      sandbox.eval('File.write("/gate/computing", "1"); nil until File.exist?("/gate/go"); ' + touch)
      nil
    rescue RuntimeError => e
      e.message
    end
    print [raised, seen, sandbox.eval("Host::Pass.call(2)").value].inspect
  RUBY

  # @behavior S-227
  def test_a_trap_that_raises_as_the_guest_computes_ends_that_run
    skip "Windows has no SIGUSR1" if Gem.win_platform?

    %i[hold release].each do |gvl|
      assert_equal '["trapped", [], 2]', run_child(gvl, :service),
                   "Sandbox#eval (gvl: #{gvl}) on the main Thread, whose trap handler raises as the guest " \
                   "computes, must raise the handler's exception once the run ends, never reach the Service, " \
                   "and let the next run answer"
    end
  end

  # @behavior S-229
  def test_a_trap_that_raises_as_the_guest_computes_never_reaches_a_mounts_block
    skip "Windows has no SIGUSR1" if Gem.win_platform?

    %i[hold release].each do |gvl|
      assert_equal '["trapped", [], 2]', run_child(gvl, :mount),
                   "Sandbox#eval (gvl: #{gvl}) on the main Thread, whose trap handler raises as the guest " \
                   "computes before it opens a mounted file, must raise the handler's exception once the run " \
                   "ends, and the mount's block that rescues every error must never see it"
    end
  end

  # Prints what a run the handler starts raised and what the run it landed
  # on answers.
  NESTING_CHILD = <<~RUBY
    require "kobako"
    require "tmpdir"
    gate = Dir.mktmpdir
    wasm = ENV.fetch("KOBAKO_WASM")
    sandbox = Kobako::Sandbox.new(wasm_path: wasm, gvl: ARGV.fetch(0).to_sym)
                             .mount("/gate", Kobako::Filesystem::Bind.new(gate), access: :read_write)
    sandbox.bind("Host::Each", ->(&block) { block.call })
    other = Kobako::Sandbox.new(wasm_path: wasm)
    started = nil
    trap("USR1") do
      started = begin
        other.eval("1").value
      rescue Kobako::TrapError => e
        e.message
      end
      File.write(File.join(gate, "go"), "1")
    end
    Process.detach(spawn("until [ -e \#{gate}/computing ]; do sleep 0.01; done; kill -USR1 \#{Process.pid}"))
    computes = 'File.write("/gate/computing", "1"); nil until File.exist?("/gate/go"); 2'
    computes = "Host::Each.call { \#{computes} }" if ARGV.fetch(1) == "block"
    answered = sandbox.eval(computes).value
    print [started, answered, other.eval("3").value].inspect
  RUBY

  # @behavior S-303
  def test_a_run_a_trap_handler_starts_as_the_guest_computes_is_refused
    skip "Windows has no SIGUSR1" if Gem.win_platform?

    %w[hold release].product(%w[script block]).each do |gvl, computing|
      assert_equal '["Sandbox#eval failed: a run cannot start while its Fiber\'s run is running its guest", 2, 3]',
                   run_ruby(NESTING_CHILD, gvl, computing),
                   "Sandbox#eval inside a trap handler that lands as another Sandbox#eval (gvl: #{gvl}) " \
                   "computes in its #{computing} on the main Thread must raise Kobako::TrapError, the run it " \
                   "landed on must still answer, and a run after both must answer"
    end
  end

  private

  def run_child(gvl, callback)
    run_ruby(CHILD, gvl.to_s, callback.to_s)
  end
end
