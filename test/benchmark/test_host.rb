# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/host"

# What a reporting row's step reads of the process it runs in.
class KobakoBenchHostTest < Minitest::Test
  HOST = Kobako::Bench::Host

  # The size is the whole process's, so a collection freeing other memory
  # inside the window would hide what the write added; none runs there. The
  # write goes to a mapping of its own, as the heap would hand a String memory
  # an earlier test wrote and freed, which the process already holds.
  def test_memory_the_process_writes_is_its_own
    GC.start
    GC.disable
    before = HOST.footprint
    refute_nil before, "macOS and Linux, where the benchmark runs, must report the memory a process holds of its own"
    buffer = IO::Buffer.new(64 * 1024 * 1024, IO::Buffer::MAPPED).clear(1)

    assert_operator HOST.footprint - before, :>=, 32 * 1024 * 1024,
                    "writing 64 MiB must raise the memory the process holds of its own by most of it"
    buffer.free
  ensure
    GC.enable
  end

  def test_work_spends_cpu_time
    before = HOST.cpu_time
    200_000.times { Object.new }

    assert_operator HOST.cpu_time, :>, before, "running Ruby code must spend process CPU time"
  end

  # A waiting child is read from outside, as waking it to report would
  # spend the CPU the reading is after.
  def test_another_process_cpu_time_is_read_without_waking_it
    signals = Array.new(2) { IO.pipe }
    pid = fork { spin_when_told(*signals, 0.2) }

    assert_operator spent_spinning(pid, *signals), :>=, 0.1,
                    "a child that spent 0.2 s of CPU spinning must be read as having used most of it"
    cpu_time = HOST.cpu_time(pid)
    sleep(0.2)
    assert_in_delta cpu_time, HOST.cpu_time(pid), 0.01, "a child left waiting must be read as spending nothing more"
  ensure
    Process.kill(:KILL, pid) && Process.wait(pid) if pid
    signals.flatten.each(&:close)
  end

  # The CPU time child +pid+ is read to have spent from before it is told
  # to spin until it says it has.
  def spent_spinning(pid, start, done)
    idle = HOST.cpu_time(pid)
    start.last.puts("spin")
    done.first.gets
    HOST.cpu_time(pid) - idle
  end

  # A child's life: wait to be told on +start+, spin until it has spent
  # +seconds+ of its own CPU time, however busy the machine, say so on
  # +done+, then wait until it is killed.
  def spin_when_told(start, done, seconds)
    start.first.gets
    began = Process.clock_gettime(Process::CLOCK_PROCESS_CPUTIME_ID)
    nil while Process.clock_gettime(Process::CLOCK_PROCESS_CPUTIME_ID) - began < seconds
    done.last.puts("spun")
    sleep
  end
end
