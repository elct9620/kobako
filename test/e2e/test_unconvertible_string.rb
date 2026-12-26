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
    [UNCONVERTIBLE, "s3cr3t\xFF"].each do |argument|
      assert_equal "Service yielded a value the block cannot receive: String cannot be converted to UTF-8",
                   message_read_from(->(&block) { block.call(argument) }),
                   "the message a guest reads for a yielded String tagged #{argument.encoding} over bytes that " \
                   "are not must be the host's own wording, spelling none of its bytes"
    end
  end

  # @behavior CD-056
  def test_a_service_answer_spells_none_of_its_bytes
    assert_equal "Sandbox could not write the Service's answer: String cannot be converted to UTF-8",
                 message_read_from(->(&_) { UNCONVERTIBLE }),
                 "the message a guest reads for a service's answer that cannot be converted to UTF-8 must be " \
                 "the host's own wording, spelling none of its bytes"
  end

  # @behavior CD-059
  def test_a_service_answer_holding_a_host_object_crosses_as_a_handle
    object = Object.new
    [[object, "text"], [object, UNCONVERTIBLE], ["s3cr3t\xFF", object]].each do |answer|
      assert_equal "Kobako::Handle", eval_with(->(&_) { answer }, "Probe::Hold.call.class.to_s"),
                   "a service answering a list of a host object and a String must reach the guest as one Handle, " \
                   "whether or not the String converts to UTF-8 (#{answer.map(&:class)})"
    end
  end

  # A list and a map holding themselves, each beside such a String on either
  # side, so one is met before the depth is and one after.
  # @behavior CD-060
  def test_a_service_answer_nesting_without_end_is_refused_for_it
    [[].tap { |list| list << list }, {}.tap { |map| map["self"] = map }].each do |cyclic|
      [["\xFF", cyclic], [cyclic, "\xFF"], { "\xFF" => cyclic }, { "key" => cyclic, "last" => "\xFF" }].each do |answer|
        error = assert_raises(Kobako::ServiceError) { eval_with(->(&_) { answer }, "Probe::Hold.call.class.to_s") }

        assert_match(/nests deeper than/, error.message,
                     "a service answering a value that nests without end must fail as the service's, saying so, " \
                     "wherever a String that cannot be converted stands beside it")
      end
    end
  end

  # @behavior CD-057
  def test_a_run_argument_raises_argument_error
    [UNCONVERTIBLE, "\xFF"].each do |argument|
      error = assert_raises(ArgumentError) { marking_sandbox([]).run(:Echo, argument) }

      assert_equal "a #run argument cannot cross the sandbox boundary: String cannot be converted to UTF-8",
                   error.message,
                   "Sandbox#run with a String tagged #{argument.encoding} over bytes that are not must raise " \
                   "ArgumentError saying so"
    end
  end

  # @behavior CD-057
  def test_a_refused_run_argument_reaches_no_guest_code
    ran = []
    sandbox = marking_sandbox(ran)
    assert_raises(ArgumentError) { sandbox.run(:Echo, UNCONVERTIBLE) }

    assert_empty ran, "Sandbox#run refusing its argument must run no guest code, the preloaded code included"
    sandbox.run(:Echo, "text")
    refute_empty ran, "the same sandbox given text must run the guest code this test watches for"
  end

  private

  # A sandbox whose preloaded code reports to +ran+ as it runs.
  def marking_sandbox(ran)
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.bind("Probe::Ran", -> { (ran << true) && nil })
    sandbox.preload(code: "Echo = ->(value) { Probe::Ran.call; value }", name: :Echo)
    sandbox
  end

  def message_read_from(service) = eval_with(service, READ_MESSAGE)

  def eval_with(service, script)
    sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)
    sandbox.bind("Probe::Hold", service)
    sandbox.eval(script).value
  end
end
