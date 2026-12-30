# frozen_string_literal: true

require_relative "../handle"
require_relative "../errors"

module Kobako
  module Codec
    module HandleWalk # :nodoc:
      # Inclusive Integer range the msgpack gem encodes without raising
      # +RangeError+ at encode time — signed +int 64+ minimum through
      # unsigned +uint 64+ maximum, the range every wire Integer fits.
      # Anchored as a +Range+ so #primitive_type? stays a single
      # dispatch line. This is the codec's encode domain — not to
      # be confused with the Handle id range, which lives on
      # +Kobako::Handle+ as +MIN_ID+ / +MAX_ID+ (1..2^31 − 1) and
      # represents a different concept entirely.
      MSGPACK_INT_RANGE = (-(2**63)..((2**64) - 1))

      # Kernel's own, since a value of a subclass could answer for itself.
      CLASS_OF = Kernel.instance_method(:class)
      SINGLETON_METHODS = Kernel.instance_method(:singleton_methods)
      private_constant :CLASS_OF, :SINGLETON_METHODS

      # Whether +value+ falls in the codec's closed type set. The +depth+ bound
      # makes a self-referential container —
      # reachable as a cyclic Hash key on the +#run+ argument path — read as
      # non-representable rather than looping.
      def self.representable?(value, depth = 0)
        return false if depth > MAX_NESTING_DEPTH

        primitive_type?(value) || container_representable?(value, depth)
      end

      # Each Handle a decoded value holds, as the object it stands for. A
      # Handle here was decoded off the wire, never forged by the guest, and
      # +handles.fetch+ refuses an id with no live binding.
      def self.deep_restore(value, handles)
        case value
        when ::Array then value.map { |element| deep_restore(element, handles) }
        when ::Hash
          # Rebuilt with each key restored: two distinct Handle keys that
          # resolve to equal host objects collapse to the later pair, as in
          # any Ruby Hash. The guest authored this payload, so that collapse
          # is its own concern, not a fidelity guarantee the host owes it.
          hash_of(value.map { |key, val| [deep_restore(key, handles), deep_restore(val, handles)] })
        when Kobako::Handle then handles.fetch(value.id)
        else value
        end
      end

      class << self
        private

        # The guest chose the keys, so a host object that cannot be one, as
        # a BasicObject without +hash+, fails the guest's value rather than
        # raising the host's own error.
        def hash_of(pairs)
          pairs.to_h
        rescue StandardError
          raise Kobako::SandboxError, "a Hash key stands for a host object that cannot be a key"
        end

        def primitive_type?(value)
          case value
          when ::NilClass, ::TrueClass, ::FalseClass, ::Float, ::Symbol, Kobako::Handle then true
          when ::String then packable?(value)
          when ::Integer then MSGPACK_INT_RANGE.cover?(value)
          else false
          end
        end

        # Whether the packer takes the String +value+ for one of Ruby's own,
        # which only it can tell: Ruby has no question for a singleton class
        # holding no method. One it cannot convert to UTF-8 still is.
        def packable?(value)
          FACTORY.dump(value)
          true
        rescue UnsupportedTypeError
          false
        rescue ::EncodingError
          true
        end

        # Whether +value+, a kind of +type+, is an object of its author's own,
        # of a subclass or with a method of its own, so what it holds stays
        # with the host.
        def authored?(value, type)
          CLASS_OF.bind_call(value) != type || SINGLETON_METHODS.bind_call(value).any?
        end

        def container_representable?(value, depth)
          case value
          when ::Array then !authored?(value, ::Array) && all_representable?(value, depth + 1)
          when ::Hash  then !authored?(value, ::Hash) && all_representable?(value.keys + value.values, depth + 1)
          else false
          end
        end

        def all_representable?(members, depth)
          members.all? { |member| representable?(member, depth) }
        end
      end
    end
  end
end
