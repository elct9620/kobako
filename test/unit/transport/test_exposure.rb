# frozen_string_literal: true

require "test_helper"
require "delegate"
require "forwardable"

# The default Exposure is drawn around authorship: an object without a
# narrowing predicate of its own exposes what its own class and the object
# itself define in source. These cases pin the edges the real guest cannot
# conveniently reach — how a predicate is recognised, which definitions
# count as built in, and the per-table class cache — while
# test/e2e/test_own_surface.rb walks the same rule through a live Sandbox.
class TestExposure < Minitest::Test
  class DefinesHelper
    def helper = :base
  end

  class OwnsGet < DefinesHelper
    attr_reader :name

    def get = :got
    def to_s = "store"
  end

  # A predicate answering everything, reachable only through a public
  # definition — a forwarder in front of it must not borrow it.
  class PermitsEveryName
    def secret = :secret
    def respond_to_guest?(_name) = true
  end

  # Claims to respond to every name without defining any of them.
  class ClaimsEveryName
    def respond_to_missing?(_name, _include_private = false) = true
    def method_missing(name, *) = name
  end

  # Defines no respond_to? of its own, so any reflection on it has to be
  # bound from Kernel.
  class LacksKernel < BasicObject
    def ping = :pong
  end

  def exposes?(object, name) = Kobako::Transport::Exposure.of(object).exposes?(name)

  # @behavior T-129 T-208
  def test_a_subclass_exposes_its_own_methods_and_accessors_but_not_its_parents
    store = OwnsGet.new

    %i[get name to_s].each do |own|
      assert exposes?(store, own), "#{own} defined in the object's own class through Exposure.of must be exposed"
    end
    refute exposes?(store, :helper), "a superclass method through Exposure.of must not be exposed"
  end

  # @behavior T-210
  def test_a_platform_method_written_in_ruby_is_built_in_too
    queue = Thread::Queue.new

    refute exposes?(queue, :pop),
           "a core method whose source is the platform's own through Exposure.of must not be exposed"
  end

  # @behavior T-227
  def test_only_public_singleton_methods_join_the_surface
    object = Object.new
    def object.ping = :pong
    object.singleton_class.class_eval { protected def secret = :secret }

    assert exposes?(object, :ping), "a public singleton method through Exposure.of must be exposed"
    refute exposes?(object, :secret), "a protected singleton method through Exposure.of must not be exposed"
  end

  # @behavior T-126
  def test_a_private_singleton_predicate_narrows_the_object
    object = OwnsGet.new
    object.define_singleton_method(:respond_to_guest?) { |name| name == :name }
    object.singleton_class.class_eval { private :respond_to_guest? }

    assert exposes?(object, :name), "a name a singleton predicate permits through Exposure.of must be exposed"
    refute exposes?(object, :get), "a name a singleton predicate denies through Exposure.of must not be exposed"
  end

  # @behavior T-215
  def test_answering_every_name_is_not_a_predicate
    refute exposes?(ClaimsEveryName.new, :anything),
           "an object whose respond_to_missing? answers every name through Exposure.of must not expose dynamic names"
  end

  # @behavior T-214
  def test_a_forwarder_does_not_borrow_its_targets_predicate
    forwarder = SimpleDelegator.new(PermitsEveryName.new)

    refute exposes?(forwarder, :secret),
           "a forwarder in front of a permissive predicate through Exposure.of must expose nothing"
  end

  # @behavior T-256
  def test_a_forwarder_that_narrows_itself_is_asked
    forwarder = Class.new(SimpleDelegator) { private def respond_to_guest?(name) = name == :secret }
                     .new(PermitsEveryName.new)

    assert exposes?(forwarder, :secret),
           "a forwarder defining its own predicate through Exposure.of must be asked rather than emptied"
  end

  # @behavior T-257
  def test_a_basic_object_derives_without_its_own_reflection
    assert exposes?(LacksKernel.new, :ping), "a BasicObject's own method through Exposure.of must be exposed"
  end

  # @behavior T-258
  def test_one_table_enumerates_a_class_once_and_still_adds_singletons
    surfaces = {}.compare_by_identity
    plain = OwnsGet.new
    singleton = OwnsGet.new
    def singleton.tag = :tag

    Kobako::Transport::Exposure.of(plain, surfaces)
    exposure = Kobako::Transport::Exposure.of(singleton, surfaces)

    assert_equal [OwnsGet], surfaces.keys, "two objects of one class through Exposure.of must share one cached surface"
    assert exposure.exposes?(:tag), "a singleton method through a cached class surface must still be exposed"
    refute Kobako::Transport::Exposure.of(OwnsGet.new, surfaces).exposes?(:tag),
           "a singleton method through a cached class surface must not leak to a sibling object"
  end

  # Forwardable writes its delegators in Ruby inside Ruby's own library, so
  # where a definition lives must not count against it.
  # @behavior T-129
  def test_a_method_forwardable_defines_for_the_class_is_exposed
    shelf = Class.new do
      extend Forwardable

      def_delegators :@items, :size
      def initialize = @items = [1, 2]
    end

    assert exposes?(shelf.new, :size),
           "a delegator Forwardable defines on the class through Exposure.of must be exposed"
  end
end
