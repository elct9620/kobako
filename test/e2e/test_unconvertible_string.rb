# frozen_string_literal: true

require "test_helper"

# E2E — a host String that cannot be converted to UTF-8, in each position it
# leaves the host from. Ruby's own message spells the String's bytes, so each
# refusal is worded by the host instead.
class TestE2EUnconvertibleString < Minitest::Test
  include E2eGuestHelper

  UNCONVERTIBLE = "s3cr3t\xFF".dup.force_encoding(Encoding::Shift_JIS).freeze
  READ_MESSAGE = "begin; Probe::Hold.call { |x| x }; rescue => e; e.message; end"
  private_constant :UNCONVERTIBLE, :READ_MESSAGE

  # @behavior T-397
  def test_a_yield_argument_spells_none_of_its_bytes
    assert_equal "Service yielded a value the block cannot receive: String cannot be converted to UTF-8",
                 message_read_from(->(&block) { block.call(UNCONVERTIBLE) }),
                 "the message a guest reads for a yielded String that cannot be converted to UTF-8 must be the " \
                 "host's own wording, spelling none of its bytes"
  end

  # @behavior CD-056
  def test_a_service_answer_spells_none_of_its_bytes
    assert_equal "Sandbox could not write the Service's answer: String cannot be converted to UTF-8",
                 message_read_from(->(&_) { UNCONVERTIBLE }),
                 "the message a guest reads for a service's answer that cannot be converted to UTF-8 must be " \
                 "the host's own wording, spelling none of its bytes"
  end

  # @behavior CD-057
  def test_a_run_argument_raises_argument_error
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.preload(code: "Echo = ->(value) { value }", name: :Echo)
    error = assert_raises(ArgumentError) { sandbox.run(:Echo, UNCONVERTIBLE) }

    assert_equal "a #run argument cannot cross the sandbox boundary: String cannot be converted to UTF-8",
                 error.message,
                 "Sandbox#run with a String that cannot be converted to UTF-8 must raise ArgumentError saying so"
  end

  private

  def message_read_from(service)
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.bind("Probe::Hold", service)
    sandbox.eval(READ_MESSAGE).value
  end
end
