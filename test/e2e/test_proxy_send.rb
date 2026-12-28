# frozen_string_literal: true

require "test_helper"

# E2E — a call on a service or a reference made through `send` and its kin,
# through real mruby: the host's method takes it whole, and the guest's own
# still answers first.
class TestE2EProxySend < Minitest::Test
  include E2eGuestHelper

  # A service answering what it is called with, and handing out another of
  # itself as a reference.
  class Log
    def whole(arg, key:) = [arg, key, yield]
    def other = Log.new
  end

  CALLS = ["Log", "Log.other"].product(%w[send __send__ public_send]).map { |pair| pair.join(".") }.freeze

  # @behavior T-474
  def test_a_call_through_send_reaches_a_service_whole
    CALLS.product([":whole", '"whole"']) do |sender, name|
      call = "#{sender}(#{name}, 1, key: 2) { 3 }"

      assert_equal [1, 2, 3], eval_with_log(call), "#{call} must hand the service its argument, keyword and block"
    end
  end

  # @behavior T-473 T-474
  def test_a_helper_of_the_same_name_changes_no_call_through_send
    CALLS.each do |sender|
      call = "#{sender}(:whole, 1, key: 2) { 3 }"

      assert_equal [1, 2, 3], eval_with_log("def whole(*) = \"helper\"\n#{call}"),
                   "with a top-level whole of the script's own, #{call} must still reach the service whole"
    end
  end

  # @behavior T-474
  def test_a_call_through_send_reaches_the_guests_own_method
    assert_equal [[1, 2, 3], "NoMethodError"], eval_with_log(<<~GUEST),
      def Log.local(arg, key:) = [arg, key, yield]
      refused = begin
        Log.send(:eval, "1")
      rescue NoMethodError
        "NoMethodError"
      end
      [Log.send(:local, 1, key: 2) { 3 }, refused]
    GUEST
                 "Log.send must run a method defined on Log with its argument, keyword and block, and refuse eval"
  end

  # `&:to_s` calls `__send__`, whatever a script defines at its top level.
  # @behavior T-474
  def test_every_send_reaches_the_guests_own_method
    assert_equal [%w[Log Log Log], ["Log"]], eval_with_log(<<~GUEST),
      def send(*) = "helper"
      [[Log.send(:to_s), Log.__send__(:to_s), Log.public_send(:to_s)], [Log].map(&:to_s)]
    GUEST
                 "send, __send__, public_send and &:to_s must run the constant's own to_s, with a top-level " \
                 "send of the script's own"
  end

  private

  def eval_with_log(source)
    Kobako::Sandbox.new(wasm_path: REAL_WASM).bind("Log", Log.new).eval(source).value
  end
end
