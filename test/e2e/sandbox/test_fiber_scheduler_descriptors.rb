# frozen_string_literal: true

require "test_helper"

# E2E — runs on Fibers of one Thread under Async, in a child whose host has
# no descriptor left for their waits.
class TestE2EFiberSchedulerDescriptors < Minitest::Test
  include DescriptorChild

  # Async opens what it needs before the host runs out.
  UNDER_ASYNC = <<~RUBY
    require "async"
    attempt = lambda do |run|
      run.call.value
    rescue Kobako::TrapError => e
      e.message[/Too many open files/] || e.message
    end
  RUBY

  # Every guest thread carries a run standing in a Service, and two Fibers
  # more than the descriptors left can wait then run. More guest threads
  # start the runs waiting while no run ended to leave a descriptor free.
  QUEUED_CHILD = (UNDER_ASYNC + <<~RUBY).freeze
    Kobako.max_guest_threads = 2
    gvl = ARGV.fetch(0).to_sym
    go = Queue.new
    arrived = Queue.new
    holder = Kobako::Sandbox.new(wasm_path: WASM, gvl: :release).bind("Host::Stand", -> { arrived << 1; go.pop })
    standing = Array.new(2) { Thread.new { holder.eval("Host::Stand.call").value } }
    2.times { arrived.pop }
    sandboxed = Kobako::Sandbox.new(wasm_path: WASM, gvl:, timeout: nil)
    answers = Sync do |task|
      leave(4)
      fibers = Array.new(4) { |at| task.async { attempt.(-> { sandboxed.eval(at.to_s) }) } }
      Kobako.max_guest_threads = 4
      fibers.map(&:wait)
    end
    2.times { go << 1 }
    standing.each(&:join)
    print [answers, sandboxed.stat(:waiting_runs)].inspect
  RUBY

  # Each guest computes until the next Fiber's has begun, so a run that kept
  # the Thread from the Fiber after it would never end.
  MEETING = (UNDER_ASYNC + <<~RUBY).freeze
    sandboxed = Kobako::Sandbox.new(wasm_path: WASM, gvl: :release, timeout: 20, memory_limit: nil)
                               .mount("/t", Kobako::Filesystem::Tmpfs.new, access: :read_write)
    meet = ->(me, other) { %(File.write("/t/\#{me}", "1"); nil until File.exist?("/t/\#{other}"); :met) }
  RUBY

  # The second Fiber finds none left, and two are free by the third.
  WAITED_ON_CHILD = (MEETING + <<~RUBY).freeze
    answers = Sync do |task|
      leave(0)
      first = task.async { attempt.(-> { sandboxed.eval(meet.("a", "c")) }) }
      second = task.async { attempt.(-> { sandboxed.eval(meet.("b", "c")) }) }
      OPEN_FILES.pop(2).each(&:close)
      third = task.async { attempt.(-> { sandboxed.eval(meet.("c", "a")) }) }
      [first, second, third].map(&:wait)
    end
    print answers.inspect
  RUBY

  # The scheduler runs blocking operations on one thread, as Async's worker
  # pool does by default. The second run's guest computes until the third's
  # called a Service, so a wait of each on that thread would never end.
  ONE_WORKER_CHILD = (MEETING + <<~RUBY).freeze
    JOBS = Thread::Queue.new
    Thread.new { while (work, done = JOBS.pop) do done << work.call end }
    Async::Scheduler.define_method(:blocking_operation_wait) do |work|
      done = Thread::Queue.new
      JOBS << [work, done]
      done.pop
    end
    go = Thread::Queue.new
    sandboxed.bind("Host::Stand", -> { go.pop }).bind("Host::Ping", -> { 1 })
    answers = Sync do |task|
      leave(0)
      first = task.async { attempt.(-> { sandboxed.eval("Host::Stand.call") }) }
      second = task.async { attempt.(-> { sandboxed.eval('nil until File.exist?("/t/c"); :met') }) }
      third = task.async { attempt.(-> { sandboxed.eval('Host::Ping.call; File.write("/t/c", "1"); :met') }) }
      rest = [second, third].map(&:wait)
      go << 1
      [first.wait, *rest]
    end
    print answers.inspect
  RUBY

  # The Host App let go of Binds, which give their descriptors back as they
  # are collected. A File does only later on Ruby 3.3.
  GARBAGE_CHILD = (MEETING + <<~RUBY).freeze
    answers = Sync do |task|
      binds = Array.new(8) { Kobako::Filesystem::Bind.new(HOSTS) }
      leave(0)
      binds.clear
      [%w[a b], %w[b a]].map { |me, other| task.async { attempt.(-> { sandboxed.eval(meet.(me, other)) }) } }.map(&:wait)
    end
    print answers.inspect
  RUBY

  # @behavior S-317
  def test_fibers_waiting_for_a_guest_thread_with_no_descriptor_left_answer_or_raise
    %w[hold release].each do |gvl|
      assert_equal '[[0, 1, "Too many open files", "Too many open files"], 0]', run_descriptor_child(QUEUED_CHILD, gvl),
                   "Sandbox#eval runs (gvl: #{gvl}) on four Fibers of one Thread under Async, waiting for a guest " \
                   "thread with descriptors for two of them, must answer on two and raise the host's refusal on two"
    end
  end

  # @behavior S-317
  def test_a_fiber_whose_run_has_no_descriptor_to_wait_on_leaves_its_thread_to_the_others
    assert_equal '[:met, "Too many open files", :met]', run_descriptor_child(WAITED_ON_CHILD),
                 "a Sandbox#eval with gvl: :release on a Fiber under Async with no descriptor left must raise the " \
                 "host's refusal, and the runs on the Thread's other Fibers must each finish"
  end

  # @behavior S-317
  def test_fibers_with_no_descriptor_to_wait_on_raise_where_a_scheduler_has_one_worker
    assert_equal '[1, "Too many open files", "Too many open files"]', run_descriptor_child(ONE_WORKER_CHILD),
                 "Sandbox#eval runs with gvl: :release on Fibers with no descriptor left, under a scheduler that " \
                 "runs one blocking operation at a time, must raise the host's refusal rather than wait on each other"
  end

  # @behavior S-317
  def test_a_fiber_whose_run_finds_no_descriptor_waits_on_one_garbage_held
    assert_equal "[:met, :met]", run_descriptor_child(GARBAGE_CHILD),
                 "Sandbox#eval runs with gvl: :release on two Fibers under Async, in a process with no " \
                 "descriptor free but those of Binds nothing refers to, must each finish"
  end
end
