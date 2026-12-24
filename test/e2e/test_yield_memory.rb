# frozen_string_literal: true

require "test_helper"

# E2E — what a finished yield leaves in the guest while its service goes on
# yielding within the same call.
class TestE2EYieldMemory < Minitest::Test
  include E2eGuestHelper

  YIELDS = 2_000

  # Each block makes 16 KiB, so the yields together make twice the limit.
  ENDINGS = {
    "answers a String" => 'Probe::Repeats.call { "x" * 16_384 }; :done',
    "raises a message" => 'Probe::Repeats.call { raise "x" * 16_384 }; :done'
  }.freeze

  # @behavior T-401
  def test_a_service_yielding_many_times_keeps_no_finished_yields_memory
    ENDINGS.each do |ending, script|
      sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM, memory_limit: 16 << 20)
      sandbox.bind("Probe::Repeats", method(:repeat))

      assert_equal :done, sandbox.eval(script).value,
                   "a service yielding #{YIELDS} times to a block that #{ending} of 16 KiB must finish under a " \
                   "memory_limit of 16 MiB, as no finished yield keeps its own"
    end
  end

  private

  def repeat(&block)
    YIELDS.times do
      block.call
    rescue Kobako::BlockError
      nil
    end
    nil
  end
end
