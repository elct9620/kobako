# frozen_string_literal: true

require "test_helper"

# E2E — how a run's usage splits its wall time through the real Guest Binary:
# the cpu time the guest ran, and the pauses it was not running for, a sleep
# of its own or a Service's code, which wait on no resource.
class TestSandboxUsagePauses < Minitest::Test
  include E2eGuestHelper

  NAP = 0.05
  SLEEP = "IO.select(nil, nil, nil, #{NAP}); 1".freeze

  # A Service that sleeps, and yields to a block once it has, keeping how long
  # the block took.
  class Naps
    attr_reader :block_took

    def nap = sleep(NAP)

    def nap_then_yield
      sleep(NAP)
      start = Process.clock_gettime(Process::CLOCK_MONOTONIC)
      yield
      @block_took = Process.clock_gettime(Process::CLOCK_MONOTONIC) - start
    end
  end

  # @behavior S-267
  def test_a_run_reports_the_time_its_guest_ran
    usage = Kobako::Sandbox.new(wasm_path: REAL_WASM).eval("(1..1000).reduce(:+)").usage

    assert_operator usage.cpu_time, :>, 0.0, "a computing #eval must report a cpu_time above zero"
    assert_operator usage.cpu_time, :<=, usage.wall_time, "that run's cpu_time must be at most its wall_time"
  end

  # The guest sets its sleep's due before the wait begins, so the pause
  # falls short of the sleep by that step; half the sleep still tells a
  # sleep kept out of the cpu time from one counted in it.
  # @behavior S-268
  def test_a_guests_sleep_counts_in_the_wall_time_but_not_in_the_cpu_time
    assert_operator pause_of(permissive.eval(SLEEP).usage), :>, NAP / 2,
                    "a guest sleeping #{NAP} s through IO.select must leave more than half of it " \
                    "between wall_time and cpu_time"
  end

  # @behavior S-269
  def test_a_guests_sleep_is_no_delay
    delays = permissive(gvl: :release).eval(SLEEP).usage.delays

    assert_equal [0, 0, 0], delays.values_at(:io, :lock, :gvl).map { |delay| delay[:count] },
                 "a guest sleeping through IO.select with the GVL released must count no io, lock, or gvl wait"
  end

  # @behavior S-270
  def test_a_services_time_is_not_cpu_time
    usage = run_napper("Host::Napper.nap").usage

    assert_operator pause_of(usage), :>=, NAP,
                    "a Service sleeping #{NAP} s must leave at least that between wall_time and cpu_time"
  end

  # @behavior S-278
  def test_a_mount_blocks_time_is_not_cpu_time
    tmpfs = Kobako::Filesystem::Tmpfs.new({ "note.txt" => "hi" })
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM).mount("/data", tmpfs, access: :read) do |*|
      sleep(NAP)
      true
    end

    assert_operator pause_of(sandbox.eval('File.read("/data/note.txt")').usage), :>=, NAP,
                    "a Mount block sleeping #{NAP} s on an open must leave at least that between wall_time " \
                    "and cpu_time"
  end

  # @behavior S-271
  def test_a_block_a_service_yields_to_counts_in_the_cpu_time
    napper = Naps.new
    usage = run_napper("Host::Napper.nap_then_yield { (1..300_000).reduce(:+) }", napper).usage

    assert_operator usage.cpu_time, :>=, napper.block_took / 2,
                    "a block the Service yields to, computing for #{napper.block_took} s, must count in the cpu_time"
  end

  private

  def permissive(**) = Kobako::Sandbox.new(wasm_path: REAL_WASM, profile: :permissive, **)

  def run_napper(script, napper = Naps.new)
    sandbox = permissive
    sandbox.bind("Host::Napper", napper)
    sandbox.eval(script)
  end

  def pause_of(usage) = usage.wall_time - usage.cpu_time
end
