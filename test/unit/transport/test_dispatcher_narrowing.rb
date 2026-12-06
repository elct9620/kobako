# frozen_string_literal: true

require "test_helper"

# A bound object narrows its own guest-reachable surface through the opt-in
# private predicate +respond_to_guest?+: falsy for every name
# is opaque, truthy for a subset is that subset's Exposure. The predicate composes
# beneath the reflection floor and can only narrow — it never re-opens the
# +send+ / +eval+ surface the floor rejects, so the bound object never becomes
# an authority over its own security gate.
class TestDispatchGuestNarrowing < Minitest::Test
  # respond_to_guest? false for every name: holdable and passable, but the
  # guest can call nothing on it.
  class HidesEveryName
    def token = "s3cr3t"
    def decrypt = "plain"

    private

    def respond_to_guest?(_name) = false
  end

  # respond_to_guest? truthy for a chosen subset: the Exposure is that subset.
  class ExposesASubset
    def headers = { authorization: "Bearer x" }
    def body = "private"

    private

    def respond_to_guest?(name) = name == :headers
  end

  # respond_to_guest? permits every name; the floor must still reject the
  # reflection surface, so a bound object cannot widen past it.
  class PermitsEveryName
    def safe = "ok"

    private

    def respond_to_guest?(_name) = true
  end

  # No predicate: the methods its own class defines stay reachable.
  class LacksPredicate
    def hello = "hi"
  end

  # No predicate, and none of Kernel's reflection to ask it through.
  class LacksKernel < BasicObject
    def hello = "hi"
  end

  # A dynamic Service resolves names through +method_missing+; its predicate
  # permits every name. respond_to_guest? answers permission, not existence,
  # so a permitted name that the dynamic dispatch cannot satisfy still *runs*
  # and fails as a runtime fault — it is never the undefined narrowing fault.
  class ResolvesDynamically
    def respond_to_missing?(_name, _include_private = false) = true

    def method_missing(name, *)
      return "dynamic:#{name}" if name == :known

      raise "no handler for #{name}"
    end

    private

    def respond_to_guest?(_name) = true
  end

  def setup
    @handles = Kobako::Catalog::Handles.new
    @services = Kobako::Catalog::Services.new
    { Cred: HidesEveryName.new, Report: ExposesASubset.new, Wide: PermitsEveryName.new, Open: LacksPredicate.new,
      Bare: LacksKernel.new, Dyn: ResolvesDynamically.new }
      .each { |name, service| @services.bind("Cfg::#{name}", service) }
    @yield = ->(_bytes) { raise "no block" }
  end

  def dispatch(target, method, args = [])
    call = DispatcherHelpers.call_for(target, method, args)
    DispatcherHelpers.reify(Kobako::Transport::Dispatcher.dispatch(call, @services, @handles,
                                                                   Kobako::Transport::BlockFailure.new, @yield))
  end

  # The undefined fault discloses nothing about which methods the object
  # defines — opacity must not leak its surface through a distinct error.
  # @behavior T-124 T-197
  def test_opaque_object_rejects_every_method
    %w[token decrypt].each do |meth|
      resp = dispatch("Cfg::Cred", meth)
      assert_equal false, resp.ok?,
                   "an opaque object's #{meth} through guest dispatch must be rejected, not invoked on the host"
      assert_equal "undefined", resp.payload.type,
                   "the opaque object's rejection must surface as the undefined fault"
    end
  end

  # The headline credential path: an opaque object handed back as a Capability
  # Handle and reached by the guest as a Handle target is narrowed
  # by the same chokepoint as a bound constant — the guest holds it but calls nothing.
  # @behavior T-125 T-197
  def test_opaque_object_is_narrowed_through_a_handle_target
    id = @handles.alloc(HidesEveryName.new).id
    resp = dispatch(id, "token")
    assert_equal false, resp.ok?,
                 "an opaque object reached as a Handle target must be narrowed identically to a bound constant"
    assert_equal "undefined", resp.payload.type,
                 "the Handle-target rejection must surface as the undefined fault"
  end

  # @behavior T-126 T-197
  def test_a_subset_predicate_exposes_only_the_permitted_names
    permitted = dispatch("Cfg::Report", "headers")
    assert_equal true, permitted.ok?,
                 "a permitted method through guest dispatch must stay reachable"
    assert_equal({ authorization: "Bearer x" }, permitted.payload,
                 "the permitted method through guest dispatch must return its value across the boundary")

    denied = dispatch("Cfg::Report", "body")
    assert_equal false, denied.ok?,
                 "a method outside the object's Exposure through guest dispatch must be rejected"
    assert_equal "undefined", denied.payload.type,
                 "the non-permitted method rejection must surface as the undefined fault"
  end

  # @behavior T-127
  def test_predicate_cannot_widen_past_the_reflection_floor
    rce = dispatch("Cfg::Wide", "send", [:eval, "1"])
    assert_equal false, rce.ok?,
                 "send must stay rejected by the floor even when the predicate permits every name"
    assert_equal "undefined", rce.payload.type,
                 "send must be rejected by the reflection floor as undefined, not incidentally by the predicate"

    own = dispatch("Cfg::Wide", "safe")
    assert_equal true, own.ok?,
                 "the object's own Service method must stay reachable when its predicate permits the name"
    assert_equal "ok", own.payload
  end

  # respond_to_guest? answers permission, not existence: a permitted name is
  # still subject to the method actually running. A dynamic method_missing
  # Service that cannot satisfy the name fails as a runtime fault, never
  # as the undefined narrowing fault — so a truthy predicate never disguises a
  # failed dispatch as a narrowing rejection.
  # @behavior T-128 T-198
  def test_permitted_dynamic_name_runs_rather_than_being_narrowed
    handled = dispatch("Cfg::Dyn", "known")
    assert_equal true, handled.ok?,
                 "a permitted name the dynamic Service satisfies must run and return its value"
    assert_equal "dynamic:known", handled.payload,
                 "the dynamic dispatch result must cross the boundary as the Service value"

    boom = dispatch("Cfg::Dyn", "missing")
    assert_equal false, boom.ok?,
                 "a permitted name the dynamic Service cannot satisfy must fail at dispatch, not be narrowed away"
    assert_equal "runtime", boom.payload.type,
                 "the failed dynamic dispatch must surface as a runtime fault, not the undefined narrowing fault"
  end

  # Permission is not existence: an object with no method_missing that the
  # predicate permits a name for still has nothing to run under it.
  # @behavior T-228
  def test_a_permitted_name_with_no_method_is_refused_as_undefined
    resp = dispatch("Cfg::Wide", "nothing_here")
    assert_equal [false, "undefined"], [resp.ok?, resp.payload.type],
                 "a name the predicate permits but the object lacks through guest dispatch must be refused as undefined"
  end

  # @behavior T-129
  def test_object_without_predicate_exposes_the_methods_it_defines_itself
    resp = dispatch("Cfg::Open", "hello")
    assert_equal true, resp.ok?,
                 "a method its own class defines on an object without respond_to_guest? through guest dispatch " \
                 "must answer"
    assert_equal "hi", resp.payload
  end

  # @behavior T-129
  def test_basic_object_without_predicate_exposes_the_methods_it_defines_itself
    resp = dispatch("Cfg::Bare", "hello")
    assert_equal [true, "hi"], [resp.ok?, resp.payload],
                 "a method its own class defines on a BasicObject without respond_to_guest? through guest dispatch " \
                 "must answer as an ordinary Service's would"
  end

  # @behavior T-130
  def test_guest_cannot_invoke_the_private_predicate_itself
    resp = dispatch("Cfg::Report", "respond_to_guest?", [:headers])
    assert_equal false, resp.ok?,
                 "respond_to_guest? through guest dispatch must be unreachable, never invoked on the host"
    assert_equal "undefined", resp.payload.type,
                 "the unreachable predicate through guest dispatch must surface as the undefined fault"
  end
end
