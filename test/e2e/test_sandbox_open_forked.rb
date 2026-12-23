# frozen_string_literal: true

require "test_helper"

# E2E — a process whose output outlives its run, read once the Host App
# forked: the child holds none of the guest's pipes, so the read ends while
# the child still lives.
class TestE2ESandboxOpenForked < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  # The guest writes more than a host pipe holds but no more than it and the
  # guest's own pipe buffer hold together, so its run ends with bytes still
  # to move. The child lives until the parent read its stdout to the end, so
  # a child holding the guest's write end leaves both waiting.
  SCRIPT = <<~RUBY
    require "kobako"
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"))
    _, stdout, _, waiter = sandbox.open("-e", "$stdout.write('y' * 73_728)", in: :null, err: :capture)
    waiter.value
    hold, release = IO.pipe
    pid = fork do
      release.close
      hold.read
      exit!(0)
    end
    hold.close
    print stdout.read.bytesize
    release.close
    Process.wait(pid)
  RUBY

  # A subscriber runs once the run ended, before the waiter returns, so the
  # child it forks lives across the parent's read.
  FORKED_FROM_SUBSCRIBER = <<~RUBY
    require "kobako"
    hold, release = IO.pipe
    pids = Queue.new
    subscriber = Object.new
    subscriber.define_singleton_method(:emit) do |_execution, _error|
      pids << fork do
        release.close
        hold.read
        exit!(0)
      end
    end
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), sample_rate: 1.0,
                                  subscribers: [subscriber])
    _, stdout, _, waiter = sandbox.open("-e", "print 'hi'", in: :null, err: :capture)
    pid = pids.pop
    hold.close
    print stdout.read
    release.close
    waiter.value
    Process.wait(pid)
  RUBY

  # A fork stops in a hook inside kobako's own, so the process opened beside
  # it holds its pipes and has not started when the child is made.
  FORKED_BEFORE_THE_START = <<~RUBY.freeze
    require "kobako"
    #{ForkingChild::PAUSING_HOOK}
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"))
    hold, release = IO.pipe
    pids = Queue.new
    $pause = true
    forking = Thread.new do
      pids << fork do
        release.close
        hold.read
        exit!(0)
      end
    end
    $paused.pop
    $pause = false
    _, stdout, _, waiter = sandbox.open("-e", "print 'hi'", in: :null, err: :capture)
    ChildHandshake.wait_until("the process never waited on the fork") { sandbox.stat(:waiting_runs) == 1 }
    $resume << 1
    pid = pids.pop
    hold.close
    print stdout.read
    release.close
    waiter.value
    forking.join
    Process.wait(pid)
  RUBY

  def setup
    super
    require_fork
  end

  # @behavior PS-026
  def test_a_forked_child_holds_none_of_an_ended_process_pipes
    assert_equal "73728", run_ruby(SCRIPT),
                 "Sandbox#open's stdout must read every byte and then the end while a child forked " \
                 "after the process ended still lives"
  end

  # @behavior PS-026
  def test_a_child_forked_by_a_subscriber_holds_none_of_the_process_pipes
    assert_equal "hi", run_ruby(FORKED_FROM_SUBSCRIBER),
                 "Sandbox#open's stdout must read its output and then the end while a child a " \
                 "subscriber forked once the process ended still lives"
  end

  # @behavior PS-038
  def test_a_child_forked_before_a_process_starts_holds_none_of_its_pipes
    assert_equal "hi", run_ruby(FORKED_BEFORE_THE_START, lifetime: 20),
                 "Sandbox#open's stdout must read its output and then the end while a child forked " \
                 "as that process waited to start still lives"
  end
end
