# frozen_string_literal: true

require "test_helper"

# Regression: a Service returning an object with a permissive method_missing
# (a builder or proxy that answers the codec's to_msgpack probe) must cross to
# the guest as a Capability Handle, not mis-encode as nil. The host codec's
# BasicObject guard makes non-wire detection an allowlist, so encode_ok wraps
# the object instead of the msgpack fallback silently dropping it.
class TestDispatchAnswersEveryNameReturn < Minitest::Test
  class AnswersEveryName
    def method_missing(_name, *) = nil
    def respond_to_missing?(_name, _include_private = false) = true
  end

  class ReturnsWidget
    def widget = AnswersEveryName.new
  end

  def setup
    @handles = Kobako::Catalog::Handles.new
    @services = Kobako::Catalog::Services.new
    @services.bind("Dsl::S", ReturnsWidget.new)
    @yield = ->(_bytes) { raise "no block" }
  end

  def dispatch(method)
    call = DispatcherHelpers.call_for("Dsl::S", method)
    DispatcherHelpers.reify(Kobako::Transport::Dispatcher.dispatch(call, @services, @handles,
                                                                   Kobako::Transport::BlockFailure.new, @yield))
  end

  # @behavior T-160
  def test_permissive_builder_return_crosses_as_handle
    resp = dispatch("widget")
    assert_equal true, resp.ok?,
                 "a Service returning a permissive method_missing object must succeed, not mis-encode as nil"
    assert_instance_of Kobako::Handle, resp.payload,
                       "a permissive method_missing return must cross as a Capability Handle, never a nil payload"
    assert_equal 1, @handles.size,
                 "the permissive return must allocate exactly one Handle entry"
  end
end
