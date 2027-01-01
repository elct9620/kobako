# frozen_string_literal: true

require "test_helper"

# E2E — a yield that brings back no outcome of the block, though the guest
# lives on. The service meets a trap at its yield; left unrescued, the guest
# meets the exchange's failure rather than the service's.
class TestE2EYieldExchangeFailure < Minitest::Test
  include E2eGuestHelper

  # A guest +String+ stops at 1 MiB, so an answer past the message cap is many.
  RESCUES = <<~RUBY
    begin
      Probe::Yields.call { Array.new(18) { "x" * 1_000_000 } }
    rescue => e
      [e.class.to_s, e.message]
    end
  RUBY

  # @behavior T-394
  def test_a_block_answer_past_the_message_cap_reaches_the_guest_as_the_exchanges_failure
    error = sandbox_yielding(&:call).eval(RESCUES).value

    assert_equal ["Kobako::Transport::Error", "block result message exceeds the size limit"], error,
                 "a guest block answering past the 16 MiB message cap inside a service's yield, the service " \
                 "rescuing nothing, must raise Kobako::Transport::Error where the guest called the service"
  end

  # The block answers past the cap the first time and raises the second.
  RESCUES_THE_FIRST_YIELD = <<~RUBY
    begin
      Probe::Yields.call { |at| at == 1 ? Array.new(18) { "x" * 1_000_000 } : raise("second") }
    rescue => e
      [e.class.to_s, e.message]
    end
  RUBY

  # @behavior T-399
  def test_a_trap_raised_after_a_later_yield_failed_is_still_the_exchanges_failure
    error = sandbox_yielding { |blk| raise([1, 2].map { |at| failure_of(blk, at) }.first) }
            .eval(RESCUES_THE_FIRST_YIELD).value

    assert_equal ["Kobako::Transport::Error", "block result message exceeds the size limit"], error,
                 "a service raising the Kobako::TrapError it rescued from its first yield, after rescuing the " \
                 "Kobako::BlockError of a second, must raise Kobako::Transport::Error where the guest called it"
  end

  # @behavior T-395
  def test_a_trap_a_service_raises_of_its_own_stays_the_services_failure
    error = assert_raises(Kobako::ServiceError) do
      sandbox_yielding { |blk| blk.call && raise(Kobako::TrapError, "another sandbox") }
        .eval("Probe::Yields.call { true }")
    end

    assert_equal "Kobako::TrapError: another sandbox", error.message,
                 "a service raising the Kobako::TrapError of a run of its own, after its yield answered, must " \
                 "fail the run as that service's failure"
  end

  private

  def failure_of(blk, argument)
    blk.call(argument)
    flunk "the yield of #{argument} must fail"
  rescue Kobako::Error => e
    e
  end

  def sandbox_yielding(&service)
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit: 256 << 20)
    sandbox.bind("Probe::Yields", ->(&blk) { service.call(blk) })
    sandbox
  end
end
