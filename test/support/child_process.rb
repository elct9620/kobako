# frozen_string_literal: true

require "rbconfig"
require "tempfile"

# A Ruby child process a test kills past its lifetime. A deadlock leaves no
# Thread of the process able to run a timeout, so code that may deadlock
# runs in a child instead.
module ChildProcess
  include GuestGuard

  # The longest a child lives before it counts as deadlocked. It only ends a
  # test that would never finish, so it sits past any slowdown a loaded host
  # causes.
  MAX_LIFETIME = 60

  # A child script's service that blocks a run on a Queue until the script
  # fills it, so the run stays in progress as long as the script needs. The
  # run tells the script it arrived, as a Thread's status reads "sleep" once
  # its run lets the GVL go, before the guest reaches the service.
  BLOCKER = <<~RUBY
    class BlocksUntilFilled
      def initialize(queue)
        @queue = queue
        @arrived = Queue.new
      end

      def wait
        @arrived << true
        @queue.pop
      end

      # Returns once a run waits in the service, or after +seconds+ for one
      # that never comes, so the script goes on to show what that run raised.
      def await_arrival(seconds = 10) = @arrived.pop(timeout: seconds)
    end
  RUBY

  # What +script+ prints, run as a child with +args+ under +env+ and the
  # source tree's +lib+ on its load path. A child that fails, or outlives a
  # +lifetime+ of seconds, flunks with what it wrote to stderr, since
  # nothing else tells a crash or a hang from a wrong answer.
  def run_ruby(script, *, env: {}, lifetime: MAX_LIFETIME)
    reader, writer = IO.pipe
    Tempfile.create("kobako-child") do |errors|
      pid = spawn_ruby(script, *, env: env, out: writer, err: errors.path)
      writer.close
      check_ended(pid, lifetime, errors.path)
      reader.read
    end
  ensure
    reader&.close
  end

  # Flunk, with the stderr at +errors+, unless +pid+ ended within +lifetime+
  # seconds and succeeded.
  def check_ended(pid, lifetime, errors)
    flunk "child never ended within #{lifetime} s:\n#{File.read(errors)}" unless finished_within?(pid, lifetime)
    flunk "child failed (#{Process.last_status}):\n#{File.read(errors)}" unless Process.last_status.success?
  end

  # +script+ started as a child, its output going where +streams+ say. The
  # child reads the real guest binary's path from +KOBAKO_WASM+, beside what
  # +env+ adds, and waits through +ChildHandshake+. Off Windows the child
  # leads a process group of its own, so what it forks dies with it.
  def spawn_ruby(script, *, env: {}, **streams)
    streams[:pgroup] = true unless Gem.win_platform?
    Process.spawn(env.merge("KOBAKO_WASM" => E2eGuestHelper::REAL_WASM), RbConfig.ruby, "-I", TestPaths.source("lib"),
                  "-r", File.expand_path("child_handshake", __dir__), "-e", script, *, **streams)
  end

  # Whether +pid+ exited within +seconds+; one that did not is killed, with
  # every process it forked, or a child stuck in a guest outlives the test.
  def finished_within?(pid, seconds = MAX_LIFETIME)
    ends = Process.clock_gettime(Process::CLOCK_MONOTONIC) + seconds
    until Process.wait(pid, Process::WNOHANG)
      next sleep(0.05) if Process.clock_gettime(Process::CLOCK_MONOTONIC) < ends

      Process.kill(:KILL, Gem.win_platform? ? pid : -pid)
      Process.wait(pid)
      return false
    end
    true
  end
end
