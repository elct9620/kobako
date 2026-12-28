# frozen_string_literal: true

require "delegate"

require_relative "reflection"

module Kobako
  module Transport
    # The methods one reference lets the guest call, fixed when the reference
    # is made. Only what the object's own class and the object define in
    # source is exposed, since a Host App cannot foresee handing over what it
    # never wrote.
    class Exposure < Data.define(:object, :names) # :nodoc:
      PREDICATE = :respond_to_guest?
      private_constant :PREDICATE

      CALLABLE = Set.new(Reflection::CALLABLE_ALLOW).freeze
      NOTHING = Set.new.freeze
      private_constant :CALLABLE, :NOTHING

      # The Exposure +object+ carries from this moment on. +surfaces+ caches
      # each class's own surface for a caller that makes many references at
      # once (a Handle table), so two objects of one class enumerate it once.
      def self.of(object, surfaces = {})
        klass = Reflection::CLASS_OF.bind_call(object)
        names = narrows_itself?(object, klass) ? nil : resolve_default_names(object, klass, surfaces)
        new(object:, names:)
      end

      # The class of +object+ when no reference may stand for it, as its
      # reachable surface is not Service behaviour; +nil+ otherwise. A
      # +Binding+ / +Method+ / +UnboundMethod+ hands the guest a callable
      # proxy onto host reflection (a returned +Binding+ reaches
      # +Binding#eval+); a +Class+ or +Module+ hands over its class-level API
      # (+File.popen+ / +read+, +Kernel.system+), which the owner-based
      # dispatch floor cannot see because a singleton-class owner matches no
      # core-module list; a +Delegator+ (+SimpleDelegator+, +DelegateClass+,
      # +WeakRef+, +Tempfile+) is a transparent forwarder whose public
      # +method_missing+ binds and calls the private method the guest names
      # (+Kernel#system+), a surface the floor reads as ordinary Service
      # behaviour.
      def self.refused_class_of(object)
        case object
        when Binding, Method, UnboundMethod, Module, Delegator
          # Delegator < BasicObject exposes no static +#class+.
          Reflection::CLASS_OF.bind_call(object)
        end
      end

      # Whether +object+ defines the narrowing predicate itself — read off
      # the method tables, so a forwarder's target or a catch-all
      # +respond_to_missing?+ cannot answer for it.
      def self.narrows_itself?(object, klass = Reflection::CLASS_OF.bind_call(object))
        klass.method_defined?(PREDICATE) || klass.private_method_defined?(PREDICATE) ||
          Reflection::PRIVATE_METHODS.bind_call(object, false).include?(PREDICATE) ||
          Reflection::SINGLETON_METHODS.bind_call(object, false).include?(PREDICATE)
      end

      # Whether the guest may call +name+ through this reference. The
      # object's own predicate is consulted with the private surface
      # included, so the guest's +public_send+ can never reach it.
      def exposes?(name)
        return names.include?(name) if names

        Reflection::SEND.bind_call(object, PREDICATE, name) ? true : false
      end

      class << self
        private

        # A callable keeps its callable names; a class-level surface or a
        # forwarder has no surface of its own to expose.
        def resolve_default_names(object, klass, surfaces)
          case object
          when Proc, Method then CALLABLE
          when Module, Delegator then NOTHING
          else with_singleton(object, surfaces[klass] ||= class_names(object, klass))
          end
        end

        def class_names(object, klass)
          names = authored_names(klass)
          case object
          when Struct, Data then names.concat(object.members)
          end
          Set.new(names).freeze
        end

        def with_singleton(object, names)
          return names if Reflection::SINGLETON_METHODS.bind_call(object, false).empty?

          names.union(authored_names(Reflection::SINGLETON_CLASS_OF.bind_call(object))).freeze
        end

        # The public methods +owner+ itself defines in Ruby source.
        def authored_names(owner)
          owner.public_instance_methods(false).select do |name|
            Reflection.authored?(owner.instance_method(name))
          end
        end
      end
    end
  end
end
