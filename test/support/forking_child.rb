# frozen_string_literal: true

# A child process that forks beside its own runs, through the real guest
# binary. A child stuck in a fork is killed past MAX_LIFETIME rather than
# hanging the suite. The prelude gives each script a service that blocks on a
# +Queue+, the outcome of a fork as the script sees it, and that outcome read
# on another thread within a bound, so a fork that does not answer at once
# never keeps the script from letting its runs go.
module ForkingChild
  include ChildProcess

  # A +_fork+ hook a script prepends before its first sandbox, so it runs
  # inside kobako's own: +pause_a_fork+ starts a fork that stops there, runs
  # held back, until the script fills +$resume+.
  PAUSING_HOOK = <<~RUBY
    $pause = false
    $paused = Queue.new
    $resume = Queue.new
    Process.singleton_class.prepend(Module.new do
      def _fork
        if $pause
          $paused << 1
          $resume.pop
        end
        super
      end
    end)
    def pause_a_fork
      $pause = true
      forking = Thread.new { fork_outcome }
      $paused.pop
      $pause = false
      forking
    end
  RUBY

  # Beside PAUSING_HOOK: signals the main Thread once the run of +waiting+
  # waits on the paused fork, and lets that fork go once the block answers,
  # when the trap handler got as far as the script needs.
  SIGNAL_THE_WAITING_THREAD = <<~RUBY
    def signal_as_it_waits(waiting)
      Thread.new do
        ChildHandshake.wait_until("the run never waited on the fork") { waiting.stat(:waiting_runs) == 1 }
        Process.kill("USR1", Process.pid)
        ChildHandshake.wait_until("the handler never got there") { yield }
        $resume << 1
      end
    end
  RUBY

  PRELUDE = <<~RUBY.freeze
    require "kobako"
    require "stringio"
    WASM = ENV.fetch("KOBAKO_WASM")
    #{BLOCKER}
    def sandbox = Kobako::Sandbox.new(wasm_path: WASM)
    def child_answers?(sandbox)
      pid = fork { exit!(sandbox.eval("1 + 1").value == 2 ? 0 : 1) }
      Process.wait(pid)
      $?.success?
    end
    def fork_outcome
      pid = fork { exit!(0) }
      Process.wait(pid)
      :forked
    rescue RuntimeError => e
      [:raised, e.message]
    end
    def fork_within(seconds)
      forking = Thread.new { fork_outcome }
      forking.join(seconds) ? forking.value : :unanswered
    end
  RUBY

  def setup
    super
    require_fork
  end

  # What +script+ prints, run with +args+ after the prelude in a child.
  def run_forking_child(script, *)
    run_ruby(PRELUDE + script, *)
  end
end
