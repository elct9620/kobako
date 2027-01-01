# frozen_string_literal: true

require "test_helper"

# E2E — yield arguments past the message cap. The service made them, so its
# yield refuses before the guest is re-entered, as it refuses a value outside
# the wire type set, and the guest learns nothing of what they held.
class TestE2EYieldOversizedArguments < Minitest::Test
  include E2eGuestHelper

  OVERSIZED_STRING = ("x" * (17 << 20)).freeze
  SECRET = "s3cr3t"

  # A host object whose every description holds what the guest must not read.
  Credential = Struct.new(:token)
  private_constant :OVERSIZED_STRING, :SECRET, :Credential

  # @behavior T-396
  def test_yield_arguments_past_the_message_cap_refuse_at_the_yield_site
    result = sandbox_yielding(OVERSIZED_STRING, rescuing: true)
             .eval("ran = false; [Probe::Yields.call { |_| ran = true }, ran]").value

    assert_equal [:recovered, false], result,
                 "a service yielding a String past the 16 MiB message cap must be able to rescue " \
                 "Kobako::YieldValueError at its yield, the guest's block never having run"
  end

  # @behavior T-396
  def test_an_unrescued_yield_past_the_message_cap_is_the_services_failure
    err = assert_raises(Kobako::ServiceError) { sandbox_yielding(OVERSIZED_STRING).eval("Probe::Yields.call { |x| x }") }

    assert_equal "Service yielded a value the block cannot receive: message exceeds the size limit", err.message,
                 "a service yielding a String past the 16 MiB message cap and rescuing nothing must " \
                 "fail Sandbox#eval as that service's failure, with the reason"
  end

  # @behavior T-397
  def test_a_refused_yield_argument_tells_the_guest_nothing_of_what_it_held
    read_message = "begin; Probe::Yields.call { |x| x }; rescue => e; e.message; end"
    values = [Credential.new(SECRET), { Credential.new(SECRET) => SECRET }, SECRET * (3 << 20)]
    messages = values.map { |value| sandbox_yielding(value).eval(read_message).value }

    assert_equal ["value has no wire representation", "message exceeds the size limit"].map { |reason|
      "Service yielded a value the block cannot receive: #{reason}"
    }, messages.uniq,
                 "the message a guest reads for a refused yield argument must be the host's own " \
                 "wording, carrying neither the argument's contents nor its class"
  end

  private

  def sandbox_yielding(value, rescuing: false)
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.bind("Probe::Yields", lambda do |&blk|
      blk.call(value)
    rescue Kobako::YieldValueError
      rescuing ? :recovered : raise
    end)
    sandbox
  end
end
