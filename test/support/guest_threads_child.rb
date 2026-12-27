# frozen_string_literal: true

# A child process whose guest threads each carry a run, through the real guest
# binary.
#
# A process keeps its guest threads for every Sandbox it runs, so a case that
# takes them all runs alone, as a child. A case reads how many the process
# keeps from the runs it started, never from the host's CPUs, so it holds on
# any host.
module GuestThreadsChild
  include ChildProcess

  PRELUDE = <<~RUBY
    require "kobako"

    WASM = ENV.fetch("KOBAKO_WASM")

    # Runs of +sandbox+ standing in a Service until the script lets each go on.
    class HoldsRuns
      attr_reader :threads

      def initialize(sandbox)
        @sandbox = sandbox
        @arrived = Queue.new
        @go = Queue.new
        @threads = []
        sandbox.bind("Host::Stand", -> { stand })
      end

      # Start runs until one waits for a guest thread, so every thread
      # carries a run standing in the Service, and answer that Thread.
      def fill
        loop do
          thread = Thread.new { @sandbox.eval("Host::Stand.call").value }
          return thread unless stands?

          @arrived.pop
          @threads << thread
        end
      end

      # Let one standing run go on, its Service answering +answer+.
      def release(answer = 1) = @go << answer

      # Let every standing run and +more+ after them go on.
      def release_all(more: 0) = (@threads.size + more).times { release }

      # Whether a run reached the Service within +seconds+.
      def await_arrival(seconds = 20) = @arrived.pop(timeout: seconds)

      # Start one more run, which waits for a guest thread, and answer its
      # Thread once the Sandbox counts +waiting+ runs waiting.
      def start_waiting(waiting)
        thread = Thread.new { @sandbox.eval("Host::Stand.call").value }
        sleep 0.001 until @sandbox.stat(:waiting_runs) == waiting
        thread
      end

      private

      def stand
        @arrived << true
        @go.pop
      end

      # Whether the run just started stands in the Service; one that waits
      # for a guest thread instead never reaches it.
      def stands?
        give_up = Process.clock_gettime(Process::CLOCK_MONOTONIC) + 20
        loop do
          return true unless @arrived.empty?
          return false if @sandbox.stat(:waiting_runs) == 1
          abort "a run neither stood in its Service nor waited" if Process.clock_gettime(Process::CLOCK_MONOTONIC) > give_up

          sleep 0.001
        end
      end
    end

    # How many guest threads the process has, where Linux names each thread.
    def guest_threads
      Dir.glob("/proc/self/task/*/comm").count { |comm| (File.read(comm) rescue "").strip == "kobako-guest" }
    end
  RUBY

  # Fibers of one Thread under Async sleep in a Service through the scheduler,
  # one more than the guest threads, so the last finds every thread carrying
  # a run that only the scheduler can let end. Prints how many runs gave no
  # answer, and how many were refused a guest thread.
  NAPPING_FIBERS = <<~RUBY
    require "async"
    counted = HoldsRuns.new(Kobako::Sandbox.new(wasm_path: WASM, gvl: :release))
    waiter = counted.fill
    counted.release_all(more: 1)
    (counted.threads + [waiter]).each(&:join)
    sandbox = Kobako::Sandbox.new(wasm_path: WASM, gvl: ARGV.fetch(0).to_sym, timeout: 30)
    sandbox.bind("Host::Nap", -> { sleep 0.3; 1 })
    runs = counted.threads.size + 1
    answers = Sync do |task|
      Array.new(runs) do
        task.async do
          sandbox.eval("Host::Nap.call").value
        rescue Kobako::TrapError => e
          e.message.include?("no guest thread is free") ? :refused : raise
        end
      end.map(&:wait)
    end
    print [runs - answers.count(1), answers.count(:refused)].inspect
  RUBY

  # A Fiber scheduler that suspends a Fiber at its first wait and never resumes
  # it. The wait reaches it as a wait on a descriptor, or on Windows as a
  # blocking operation it is offered.
  NEVER_RESUMES = <<~RUBY
    class NeverResumes
      def fiber(&) = Fiber.new(blocking: false, &).tap(&:resume)
      def io_wait(*) = Fiber.yield
      def blocking_operation_wait(*) = Fiber.yield
      def kernel_sleep(*) = Fiber.yield
      def block(*) = Fiber.yield
      def unblock(*) = nil
      def fiber_interrupt(*) = nil
      def close = nil
    end

    # Leave a run of +sandbox+ at its first wait, on a Thread that ends. The
    # Thread's value is not the Fiber, as Ruby scans the stack conservatively
    # and may keep the Thread.
    def leave_waiting(sandbox)
      Thread.new do
        Fiber.set_scheduler(NeverResumes.new)
        Fiber.schedule { sandbox.eval("1") }
        nil
      end.join
    end
  RUBY

  # What +script+ prints as a child of its own, after the prelude, run with
  # +args+.
  def run_guest_threads_child(script, *)
    run_ruby(PRELUDE + script, *)
  end
end
