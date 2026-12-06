# frozen_string_literal: true

require "test_helper"

# E2E — runs on threads of Ruby's M:N scheduler, which carries a thread on
# another native thread once it waits. Each guest stays on a thread of its
# own, so a service call answers wherever its caller went on. Each case runs
# its Threads in rounds, as the scheduler's own faults showed only once
# Threads started after others had ended. The scheduler is chosen as the
# process starts, so each case runs in a child.
class TestE2EMnThreads < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  CHILD = <<~RUBY
    require "kobako"
    answers = %i[hold release release].flat_map do |gvl|
      sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: gvl)
      sandbox.bind("Host::Pass", ->(value) { Thread.pass; sleep 0.0005; value })
      Array.new(4) do
        Thread.new { Array.new(40) { |i| sandbox.eval("Host::Pass.call(\#{i}) + Host::Pass.call(1)").value } }
      end.flat_map(&:value)
    end
    print answers == Array.new(12) { (1..40).to_a }.flatten
  RUBY

  # Two Threads write one Tmpfs through their runs, each write holding the
  # Tmpfs's root while the Mount's block sleeps. Four more build Overlays over
  # that Tmpfs, so each build waits for the root, and Ruby may go on with it
  # on another native thread once it has the lock. The script's +round+ runs
  # twice, each with Threads of its own.
  BUILDERS = <<~RUBY
    require "kobako"
    wasm = ENV.fetch("KOBAKO_WASM")
    build_over = lambda do |upper|
      Kobako::Filesystem::Overlay.new(lower: [Kobako::Filesystem::Tmpfs.new], upper: upper).class.name
    end
    writing = lambda do |upper, &building|
      writer = Kobako::Sandbox.new(wasm_path: wasm, gvl: :release)
      writer.mount("/data", upper, access: :read_write) do |_path, access|
        sleep 0.0005 if access == :read_write
        true
      end
      stop = false
      writers = Array.new(2) do |n|
        Thread.new { writer.eval(%(File.write("/data/w\#{n}", "1"); true)).value until stop }
      end
      built = building.call(-> { stop })
      stop = true
      writers.each(&:join)
      built
    end
    tally = ->(built) { built.tally.map { |answer, count| "\#{count} \#{answer}" }.join(", ") }
  RUBY

  OUTSIDE_A_RUN = <<~RUBY.freeze
    #{BUILDERS}
    round = lambda do
      upper = Kobako::Filesystem::Tmpfs.new
      writing.call(upper) do
        Array.new(4) { Thread.new { Array.new(20) { build_over.call(upper) } } }.flat_map(&:value)
      end
    end
    print tally.call(round.call + round.call)
  RUBY

  # The builds run in a Service, so each waits inside its run, and a Thread
  # waking the builders has each wait end and be made again.
  IN_A_SERVICE = <<~RUBY.freeze
    #{BUILDERS}
    round = lambda do
      upper = Kobako::Filesystem::Tmpfs.new
      builder = Kobako::Sandbox.new(wasm_path: wasm, gvl: :release)
      builder.bind("Host::Build", -> { build_over.call(upper) })
      writing.call(upper) do |stopped|
        builders = Array.new(4) { Thread.new { Array.new(20) { builder.eval("Host::Build.call").value } } }
        waker = Thread.new do
          until stopped.call || builders.none?(&:alive?)
            builders.each { |thread| thread.wakeup if thread.alive? }
            sleep 0.0002
          end
        end
        built = builders.flat_map(&:value)
        waker.join
        built
      end
    end
    print tally.call(round.call + round.call)
  RUBY

  EVERY_OVERLAY_BUILD = "160 Kobako::Filesystem::Overlay"

  # The Ruby versions whose M:N scheduler crashes a process as it ends, once
  # its Threads ran in rounds or were woken, every run having answered. The
  # version after the last one runs these tests again.
  CRASH_AT_PROCESS_END_VERSIONS = Gem::Version.new("4.0.0")..Gem::Version.new("4.0.10")

  # @behavior S-228
  def test_runs_on_threads_of_rubys_mn_scheduler_answer
    skip_without_mn_scheduler

    assert_equal "true", run_ruby(CHILD, env: mn_threads),
                 "Sandbox#eval with gvl: :hold and :release on four Threads of Ruby's M:N scheduler, each " \
                 "calling a Service that passes the Thread, in rounds of Threads started after the last " \
                 "ended, must answer every run"
  end

  # @behavior S-280
  def test_threads_of_rubys_mn_scheduler_build_overlays_through_a_lock_wait
    skip_without_mn_scheduler

    assert_equal EVERY_OVERLAY_BUILD, run_ruby(OUTSIDE_A_RUN, env: mn_threads),
                 "Kobako::Filesystem::Overlay.new on four Threads of Ruby's M:N scheduler, over a Tmpfs two " \
                 "other Threads' Sandbox#eval write, in two rounds of Threads, must answer an Overlay for " \
                 "every build"
  end

  # @behavior S-281
  def test_services_on_threads_of_rubys_mn_scheduler_build_overlays_through_a_lock_wait
    skip_without_mn_scheduler

    assert_equal EVERY_OVERLAY_BUILD, run_ruby(IN_A_SERVICE, env: mn_threads),
                 "a Service calling Kobako::Filesystem::Overlay.new, in Sandbox#eval on four Threads of Ruby's " \
                 "M:N scheduler woken as they wait, over a Tmpfs two other Threads' Sandbox#eval write, in " \
                 "two rounds of Threads, must answer an Overlay for every run"
  end

  private

  def mn_threads = { "RUBY_MN_THREADS" => "1" }

  def skip_without_mn_scheduler
    skip "Ruby's M:N scheduler runs off Windows only" if Gem.win_platform?
    return unless CRASH_AT_PROCESS_END_VERSIONS.cover?(Gem::Version.new(RUBY_VERSION))

    skip "Ruby 4.0.0 to 4.0.10 crash a process on the M:N scheduler as it ends"
  end
end
