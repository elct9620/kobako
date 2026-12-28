# frozen_string_literal: true

require "test_helper"

# E2E — which names a call on a service or a reference forwards, through real
# mruby. Kernel's private methods and a script's own top-level ones are meant
# for calls without a receiver, so neither may answer for the service.
class TestE2EProxyNames < Minitest::Test
  include E2eGuestHelper

  # A service whose methods share names with Kernel's, and which hands out
  # another of itself as a reference.
  class Log
    def warn(message) = "service warn #{message}"
    def format(message) = "service format #{message}"
    def info(message) = "service info #{message}"
    def other = Log.new
  end

  RECEIVERS = ["Log", "Log.other"].freeze

  # @behavior T-472
  def test_a_service_answers_a_name_kernel_keeps_private
    RECEIVERS.each do |receiver|
      assert_equal ["service warn 1", "service format 2"],
                   eval_with_log("[#{receiver}.warn(1), #{receiver}.format(2)]"),
                   "#{receiver}.warn and #{receiver}.format must answer what the service defines"
    end
  end

  # @behavior T-472
  def test_a_name_kernel_makes_public_stays_the_guests_own
    assert_equal [true, "Log"], eval_with_log("[Log.hash.is_a?(Integer), Log.to_s]"),
                 "Log.hash and Log.to_s must answer for the guest's own constant, reaching no service"
  end

  # @behavior T-473
  def test_a_scripts_own_helper_hides_no_service_method
    RECEIVERS.each do |receiver|
      assert_equal ["service info 1", "helper 2"],
                   eval_with_log("def info(message) = \"helper \#{message}\"\n[#{receiver}.info(1), info(2)]"),
                   "with a top-level info of the script's own, #{receiver}.info must reach the service and a " \
                   "bare info must run the helper"
    end
  end

  # A helper named as a public method the constant has changes nothing for it,
  # and one named as a method mruby calls by itself breaks no reference.
  # @behavior T-473
  def test_a_helper_named_as_the_constants_own_method_changes_no_call
    assert_equal ["Log", "service info 1"], eval_with_log(<<~GUEST),
      def to_s = "helper"
      def method_missing(name, *) = "helper"
      def initialize_copy(other) = "helper"
      [Log.to_s, Log.other.dup.info(1)]
    GUEST
                 "top-level to_s, method_missing and initialize_copy helpers must leave Log.to_s and a " \
                 "copied reference's calls as they were"
  end

  # @behavior T-473
  def test_a_snippets_own_helper_hides_no_service_method
    sandbox = with_log.preload(code: "def info(message) = Log.info(message)", name: :Helpers)

    assert_equal "service info 1", sandbox.eval("info(1)").value,
                 "a preloaded helper named info calling Log.info must reach the service"
  end

  # @behavior T-477
  def test_a_method_on_the_constant_calls_kernels_own
    assert_equal ["no block", 3, "7", "service format %d"], eval_with_log(<<~GUEST),
      def Log.block
        block_given? ? yield : "no block"
      end
      def Log.number(value) = format("%d", value)
      [Log.block, Log.block { 3 }, Log.number(7), Log.format("%d")]
    GUEST
                 "block_given? and format called without a receiver in a method defined on Log must run the " \
                 "guest's own, and Log.format from outside must still reach the service"
  end

  # @behavior T-477
  def test_a_method_on_the_constant_raises_as_any_other
    assert_equal "boom", eval_with_log(<<~GUEST),
      def Log.fail_with(message) = raise(message)
      begin
        Log.fail_with("boom")
      rescue => e
        e.message
      end
    GUEST
                 "raise in a method defined on Log must raise its message to the guest caller"
  end

  # @behavior T-477
  def test_a_method_on_the_constant_calls_the_scripts_helper
    assert_equal [[1, 2, 3], [1, 2, 3], "service info 1"], eval_with_log(<<~GUEST),
      def info(arg, key: 0) = [arg, key, yield]
      def Log.bare = info(1, key: 2) { 3 }
      def Log.sent = send(:info, 1, key: 2) { 3 }
      [Log.bare, Log.sent, Log.info(1)]
    GUEST
                 "a top-level info called without a receiver in a method defined on Log must run the helper " \
                 "with its argument, keyword and block, and Log.info must still reach the service"
  end

  private

  def with_log = Kobako::Sandbox.new(wasm_path: REAL_WASM).bind("Log", Log.new)

  def eval_with_log(source) = with_log.eval(source).value
end
