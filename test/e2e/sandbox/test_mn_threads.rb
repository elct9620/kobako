# frozen_string_literal: true

require "test_helper"

# E2E — runs on threads of Ruby's M:N scheduler, which carries a thread on
# another native thread once it gives the GVL up. Each guest stays on a thread
# of its own, so a service call answers wherever its caller went on. The
# scheduler is chosen as the process starts, so each case runs in a child.
class TestE2EMnThreads < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  CHILD = <<~RUBY
    require "kobako"
    answers = %i[hold release].flat_map do |gvl|
      sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: gvl)
      sandbox.bind("Host::Pass", ->(value) { Thread.pass; sleep 0.0005; value })
      Array.new(4) do
        Thread.new { Array.new(40) { |i| sandbox.eval("Host::Pass.call(\#{i}) + Host::Pass.call(1)").value } }
      end.flat_map(&:value)
    end
    print answers == Array.new(8) { (1..40).to_a }.flatten
  RUBY

  # Two Threads write one Tmpfs through their runs, each write holding the
  # Tmpfs's root while the Mount's block sleeps. Four more build Overlays over
  # that Tmpfs, so each build waits for the root without the GVL, and Ruby may
  # go on with it on another native thread once it has the lock.
  BUILDERS = <<~RUBY
    require "kobako"
    wasm = ENV.fetch("KOBAKO_WASM")
    upper = Kobako::Filesystem::Tmpfs.new
    writer = Kobako::Sandbox.new(wasm_path: wasm, gvl: :release)
    writer.mount("/data", upper, access: :read_write) do |_path, access|
      sleep 0.0005 if access == :read_write
      true
    end
    build = lambda do
      Kobako::Filesystem::Overlay.new(lower: [Kobako::Filesystem::Tmpfs.new], upper: upper).class.name
    end
    stop = false
    writers = Array.new(2) do |n|
      Thread.new { writer.eval(%(File.write("/data/w\#{n}", "1"); true)).value until stop }
    end
  RUBY

  OUTSIDE_A_RUN = <<~RUBY.freeze
    #{BUILDERS}
    builders = Array.new(4) { Thread.new { Array.new(20) { build.call } } }
    built = builders.flat_map(&:value)
    stop = true
    writers.each(&:join)
    print built.tally.map { |answer, count| "\#{count} \#{answer}" }.join(", ")
  RUBY

  # The builds run in a Service, so each waits inside its run, and a Thread
  # waking the builders has each wait take the GVL back to see what woke it.
  IN_A_SERVICE = <<~RUBY.freeze
    #{BUILDERS}
    builder = Kobako::Sandbox.new(wasm_path: wasm, gvl: :release)
    builder.bind("Host::Build", build)
    builders = Array.new(4) { Thread.new { Array.new(20) { builder.eval("Host::Build.call").value } } }
    waker = Thread.new do
      until stop
        builders.each { |thread| thread.wakeup if thread.alive? }
        sleep 0.0002
      end
    end
    built = builders.flat_map(&:value)
    stop = true
    [waker, *writers].each(&:join)
    print built.tally.map { |answer, count| "\#{count} \#{answer}" }.join(", ")
  RUBY

  ALL_BUILT = "80 Kobako::Filesystem::Overlay"

  # @behavior S-228
  def test_runs_on_threads_of_rubys_mn_scheduler_answer
    skip_without_mn_scheduler

    assert_equal "true", run_ruby(CHILD, env: mn_threads),
                 "Sandbox#eval with gvl: :hold and :release on four Threads of Ruby's M:N scheduler, each " \
                 "calling a Service that passes the Thread, must answer every run"
  end

  # @behavior S-280
  def test_threads_of_rubys_mn_scheduler_build_overlays_through_a_lock_wait
    skip_without_mn_scheduler
    skip_without_a_kept_native_thread

    assert_equal ALL_BUILT, run_ruby(OUTSIDE_A_RUN, env: mn_threads),
                 "Kobako::Filesystem::Overlay.new on four Threads of Ruby's M:N scheduler, over a Tmpfs two " \
                 "other Threads' Sandbox#eval write, must answer an Overlay for every build"
  end

  # @behavior S-281
  def test_services_on_threads_of_rubys_mn_scheduler_build_overlays_through_a_lock_wait
    skip_without_mn_scheduler
    skip_without_a_kept_native_thread

    assert_equal ALL_BUILT, run_ruby(IN_A_SERVICE, env: mn_threads),
                 "a Service calling Kobako::Filesystem::Overlay.new, in Sandbox#eval on four Threads of Ruby's " \
                 "M:N scheduler woken as they wait, over a Tmpfs two other Threads' Sandbox#eval write, must " \
                 "answer an Overlay for every run"
  end

  private

  def mn_threads = { "RUBY_MN_THREADS" => "1" }

  def skip_without_mn_scheduler
    skip "Ruby's M:N scheduler runs off Windows only" if Gem.win_platform?
  end

  # Ruby 3.3's M:N scheduler stops or crashes a process whose Threads wait
  # for locks, about once in seventy runs, and offers no way to keep a Thread
  # off it.
  def skip_without_a_kept_native_thread
    skip "Ruby 3.3 cannot keep a Thread on one native thread" if RUBY_VERSION < "3.4"
  end
end
