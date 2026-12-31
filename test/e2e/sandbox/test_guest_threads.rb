# frozen_string_literal: true

require "test_helper"

# E2E — the fixed count of threads a process keeps for its guests: a run past
# them waits its turn and answers once one is free.
class TestE2EGuestThreads < Minitest::Test
  include E2eGuestHelper
  include GuestThreadsChild

  # One run ends while another waits, which then reaches the Service.
  WAITS_CHILD = <<~RUBY
    sandbox = Kobako::Sandbox.new(wasm_path: WASM, gvl: ARGV.fetch(0).to_sym)
    standing = HoldsRuns.new(sandbox)
    waiter = standing.fill
    waiting = sandbox.stat(:waiting_runs)
    standing.release
    arrived = standing.await_arrival
    count_after_release = sandbox.stat(:waiting_runs)
    standing.release_all
    answers = (standing.threads + [waiter]).map(&:value).uniq
    print [standing.threads.size >= 2, waiting, arrived, count_after_release, answers].inspect
  RUBY

  # A process opened while a run already waits for a guest thread waits
  # beside it, the child reaching the print only once the Sandbox counts both.
  OPEN_WAITS_CHILD = <<~RUBY
    sandbox = Kobako::Sandbox.new(wasm_path: WASM, gvl: :release)
    standing = HoldsRuns.new(sandbox)
    waiter = standing.fill
    _, stdout, _, process = sandbox.open("-e", "print Host::Stand.call", in: :null, err: :capture)
    sleep 0.001 until sandbox.stat(:waiting_runs) == 2
    standing.release_all(more: 2)
    print [stdout.read, process.value.exitstatus, waiter.value].inspect
  RUBY

  # The child keeps to the CPUs its first argument names before it runs
  # anything, so the process counts those as its own.
  CPUS_CHILD = <<~RUBY
    system("taskset", "-cp", ARGV.fetch(0), Process.pid.to_s, out: File::NULL, exception: true)
    standing = HoldsRuns.new(Kobako::Sandbox.new(wasm_path: WASM, gvl: :release))
    waiter = standing.fill
    standing.release_all(more: 1)
    (standing.threads + [waiter]).each(&:join)
    print [standing.threads.size, guest_threads].inspect
  RUBY

  # @behavior S-285
  def test_a_run_past_the_guest_threads_answers_once_one_is_free
    %w[hold release].each do |gvl|
      assert_equal "[true, 1, true, 0, [1]]", run_guest_threads_child(WAITS_CHILD, gvl),
                   "a Sandbox#eval (gvl: #{gvl}) started while every guest thread carries a run standing in a " \
                   "Service must wait, reach its own Service once one of those runs ends, and answer with the rest"
    end
  end

  # @behavior S-286
  def test_a_process_keeps_a_guest_thread_for_each_cpu_and_never_fewer_than_two
    skip "only Linux lets a process keep to some of its CPUs with taskset" unless taskset?

    { "0-2" => "[3, 3]", "0" => "[2, 2]" }.each do |cpus, expected|
      assert_equal expected, run_guest_threads_child(CPUS_CHILD, cpus),
                   "a process kept to CPUs #{cpus} must stand as many Sandbox#eval runs in a Service at once as " \
                   "it has CPUs, and never fewer than two, the next run waiting, on as many guest threads"
    end
  end

  # @behavior S-287
  def test_a_sandbox_counts_a_run_waiting_for_a_guest_thread
    assert_equal "[true, 1, true, 0, [1]]", run_guest_threads_child(WAITS_CHILD, "release"),
                 "Sandbox#stat(:waiting_runs) must answer 1 while a Sandbox#eval waits for a guest thread, and " \
                 "0 once that run reached its Service"
  end

  # @behavior S-315
  def test_a_process_waits_for_a_guest_thread_as_any_run
    assert_equal '["1", 0, 1]', run_guest_threads_child(OPEN_WAITS_CHILD, "release"),
                 "Sandbox#open while every guest thread carries a run and a Sandbox#eval waits must count as a " \
                 "second run waiting, then reach its Service and end with status 0 once guest threads are free"
  end

  private

  def taskset?
    File.directory?("/proc/self/task") && Etc.nprocessors >= 3 &&
      system("taskset", "-V", out: File::NULL, err: File::NULL)
  end
end
