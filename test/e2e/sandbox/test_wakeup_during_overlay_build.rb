# frozen_string_literal: true

require "test_helper"

# E2E — a Thread building an Overlay over a Tmpfs another sandbox's run
# holds, woken as it waits, through the real guest binary. What wakes it and
# raises nothing leaves the build waiting, and an exception the Host App
# defers stays deferred, as across a Ruby Mutex's wait.
class TestE2EWakeupDuringOverlayBuild < Minitest::Test
  include E2eGuestHelper
  include Handshake

  class Deferred < Exception; end # rubocop:disable Lint/InheritException
  class LetThrough < Exception; end # rubocop:disable Lint/InheritException

  # What a build under the mask must answer: it raised the exception the mask
  # lets through, and the deferred one came as the mask lifted.
  ANSWER_UNDER_THE_MASK = ["LetThrough", true].freeze

  def setup
    @tmpfs = Kobako::Filesystem::Tmpfs.new
    @release = Thread::Queue.new
  end

  # @behavior S-282
  def test_an_overlay_build_goes_on_through_wakeups
    holder = hold_root
    builder = Thread.new { build }
    3.times do
      wait_until_waiting(builder)
      builder.wakeup
    end
    @release << true

    assert_equal "Kobako::Filesystem::Overlay", builder.value.tap { holder.join },
                 "Kobako::Filesystem::Overlay.new waiting on a Tmpfs another Thread's Sandbox#eval writes, " \
                 "its Thread taking Thread#wakeup three times, must answer an Overlay once the other lets go"
  end

  # @behavior S-283
  def test_a_deferred_exception_stays_deferred_across_an_overlay_build
    assert_equal ANSWER_UNDER_THE_MASK, raised_under_a_deferring_mask { |entered| (entered << true) && build },
                 "Kobako::Filesystem::Overlay.new waiting on a held Tmpfs, under Thread.handle_interrupt " \
                 "deferring one exception, with that exception and then another raised into its Thread, " \
                 "must raise the other alone, and the deferred one must be raised as the mask lifts"
  end

  # @behavior S-283
  def test_a_deferred_exception_stays_deferred_across_an_overlay_build_in_a_service
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, gvl: :release)
    raised = raised_under_a_deferring_mask do |entered|
      sandbox.bind("Host::Build", -> { (entered << true) && build })
      sandbox.eval("Host::Build.call").value
    end

    assert_equal ANSWER_UNDER_THE_MASK, raised,
                 "a Service calling Kobako::Filesystem::Overlay.new on a held Tmpfs, in Sandbox#eval under " \
                 "Thread.handle_interrupt deferring one exception, with that exception and then another " \
                 "raised into its Thread, must have Sandbox#eval raise the other alone, and the deferred " \
                 "one must be raised as the mask lifts"
  end

  private

  def build
    Kobako::Filesystem::Overlay.new(lower: [Kobako::Filesystem::Tmpfs.new], upper: @tmpfs).class.name
  end

  # What the block, which builds once it filled the queue it is handed,
  # raised inside a mask deferring Deferred, and whether Deferred came as the
  # mask lifted. Both exceptions are raised once the block's Thread waits on
  # the held Tmpfs, which is let go only once the block ended.
  def raised_under_a_deferring_mask(&block)
    holder = hold_root
    entered = Thread::Queue.new
    ended = Thread::Queue.new
    builder = Thread.new { under_a_deferring_mask(entered, ended, &block) }
    entered.pop(timeout: Handshake::MAX_WAIT)
    wait_until_waiting(builder)
    [Deferred, LetThrough].each { |exception| builder.raise(exception) }
    ended.pop(timeout: Handshake::MAX_WAIT)
    @release << true
    builder.value.tap { holder.join }
  end

  def under_a_deferring_mask(entered, ended)
    raised = nil
    Thread.handle_interrupt(Deferred => :never) do
      raised = name_of_what_raises { yield entered }
      ended << true
    end
    [raised, false]
  rescue Deferred
    [raised, true]
  end

  # The class of what the block raises, or what it answers.
  def name_of_what_raises
    yield
  rescue Exception => e # rubocop:disable Lint/RescueException
    e.class.name.split("::").last
  end

  def wait_until_waiting(builder)
    wait_until("the build never waited on the held Tmpfs, so it answered or failed first") do
      builder.status == "sleep" || !builder.alive?
    end
  end

  # A thread whose run holds the Tmpfs's root from its mount's block until
  # the release is filled, started once the block holds it.
  def hold_root
    asking = Thread::Queue.new
    holder = Kobako::Sandbox.new(wasm_path: REAL_WASM, gvl: :release)
    holder.mount("/data", @tmpfs, access: :read_write) do |_path, access|
      (asking << true) && @release.pop if access == :read_write
      true
    end
    Thread.new { holder.eval('File.write("/data/a", "1")') }.tap { asking.pop }
  end
end
