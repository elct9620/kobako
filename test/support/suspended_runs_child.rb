# frozen_string_literal: true

# A child process of two guest threads, where a run of +suspending+ keeps one
# for as long as its Fiber stays suspended in the Service, and no collection of
# Ruby's own gives it back.
module SuspendedRunsChild
  include GuestThreadsChild

  SUSPENDS = <<~RUBY
    Kobako.max_guest_threads = 2
    GC.disable
    suspending = Kobako::Sandbox.new(wasm_path: WASM)
    suspending.bind("Host::Suspend", -> { Fiber.yield })
    waiting = Kobako::Sandbox.new(wasm_path: WASM)

    # Run the block in another Thread's ensure, which Ruby reaches as the
    # process exits and the main Thread waits for that Thread to end.
    def in_an_ensure_at_exit
      standing = Queue.new
      Thread.new do
        standing << 1
        sleep
      ensure
        begin
          yield
        rescue Kobako::TrapError => e
          $stdout.syswrite(e.message[/no guest thread is free|cannot wait for a fork/])
        end
      end
      standing.pop
    end
  RUBY

  # What +script+ prints as a child of its own, run with +args+. What must
  # stand before the first Sandbox goes in +before+.
  def run_suspended_runs_child(script, *, before: "")
    run_guest_threads_child(before + SUSPENDS + script, *)
  end
end
