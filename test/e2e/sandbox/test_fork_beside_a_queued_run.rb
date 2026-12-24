# frozen_string_literal: true

require "test_helper"

# E2E — a fork beside runs that wait, or waited, for a guest thread, through
# the real guest binary. A child keeps only the Thread that forked, so nothing
# such a run holds of its process may serve the child.
class TestE2EForkBesideAQueuedRun < Minitest::Test
  include GuestThreadsChild

  def setup
    super
    require_fork
  end

  # A scheduler whose Fibers go on only as the script resumes them, so the
  # run stays between being handed a guest thread and starting on it.
  FORK_BESIDE_A_FIBER_IN_LINE = <<~RUBY
    class ResumesByHand
      attr_reader :waiting
      def fiber(&) = Fiber.new(blocking: false, &).tap(&:resume)
      def io_wait(_, events, _ = nil) = (@waiting = Fiber.current; Fiber.yield; events)
      def kernel_sleep(*) = Fiber.yield
      def block(*) = Fiber.yield
      def unblock(*) = nil
      def fiber_interrupt(*) = nil
      def close = nil
    end

    def fork_outcome
      pid = fork { exit!(0) }
      Process.wait(pid)
      :forked
    rescue RuntimeError
      :raised
    end

    sandbox = Kobako::Sandbox.new(wasm_path: WASM, gvl: :release)
    standing = HoldsRuns.new(sandbox)
    waiter = standing.fill
    in_line = Queue.new
    others_ended = Queue.new
    forking = Thread.new do
      scheduler = ResumesByHand.new
      Fiber.set_scheduler(scheduler)
      answer = nil
      Fiber.schedule { answer = sandbox.eval("6 * 7").value }
      in_line << sandbox.stat(:waiting_runs)
      Fiber.new(blocking: true) { others_ended.pop }.resume
      beside = fork_outcome
      scheduler.waiting.resume until answer
      print [beside, answer, fork_outcome].inspect
      $stdout.flush
      exit!(0)
    end
    abort "the Fiber's run never waited in line" unless in_line.pop == 2
    standing.release_all(more: 1)
    (standing.threads + [waiter]).each(&:join)
    others_ended << true
    forking.join
  RUBY

  # @behavior S-318
  def test_a_fork_beside_a_fiber_in_line_for_a_guest_thread_raises
    assert_equal "[:raised, 42, :forked]", run_guest_threads_child(FORK_BESIDE_A_FIBER_IN_LINE),
                 "Kernel#fork on a Thread whose other Fiber's Sandbox#eval waits for a guest thread must raise " \
                 "RuntimeError though no other run goes on, the run must then answer, and a fork after it must go on"
  end

  # The parent collects nothing until it forked, so each run that waited
  # still holds what it waited on.
  FORK_BEFORE_COLLECTING = <<~RUBY
    def open?(fd)
      IO.for_fd(fd, autoclose: false)
      true
    rescue Errno::EBADF
      false
    end
    # Every descriptor but the one the listing itself opens.
    def descriptors = Dir.open("/dev/fd") { |dir| dir.children.map(&:to_i) - [dir.fileno] }

    Thread.new {}.join
    standing = HoldsRuns.new(Kobako::Sandbox.new(wasm_path: WASM))
    waiter = standing.fill
    GC.disable
    before = descriptors
    more = Array.new(4) { |at| standing.start_waiting(at + 2) }
    waited_on = descriptors - before
    standing.release_all(more: 5)
    (standing.threads + [waiter] + more).each(&:join)
    reader, writer = IO.pipe
    pid = fork do
      GC.enable
      20.times do
        GC.start(full_mark: true, immediate_sweep: true)
        break if waited_on.none? { |fd| open?(fd) }
      end
      writer.write(waited_on.count { |fd| open?(fd) })
      writer.close
      exit!(0)
    end
    writer.close
    Process.wait(pid)
    print [waited_on.size >= 8, reader.read].inspect
  RUBY

  # @behavior S-319
  def test_a_forked_child_holds_no_pipe_its_parents_runs_waited_on
    assert_equal '[true, "0"]', run_guest_threads_child(FORK_BEFORE_COLLECTING),
                 "a child forked after Sandbox#eval waited for a guest thread on four Threads, and collecting " \
                 "them, must hold open none of the descriptors those runs waited on"
  end
end
