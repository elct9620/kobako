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

      # Whether +value+ falls in the codec's closed type set. The +depth+ bound
      # makes a self-referential container —
      # reachable as a cyclic Hash key on the +#run+ argument path — read as
      # non-representable rather than looping.
      def self.representable?(value, depth = 0)
        return false if depth > MAX_NESTING_DEPTH || narrows_itself?(value)

        primitive_type?(value) || container_representable?(value, depth)
      end

      # Whether +value+, of a type the wire carries, says itself what the guest
      # may call on it. Its author means it as an object, so what it holds
      # stays with the host.
      def self.narrows_itself?(value)
        case value
        when ::String, ::Array, ::Hash then value.respond_to?(:respond_to_guest?, true)
        else false
        end
      end

      # A representable +value+ with each String, Array, and Hash in it of
      # that very class.
      def self.plain(value)
        case value
        when ::String then ::String.new(value)
        when ::Array then value.map { |element| plain(element) }
        when ::Hash then value.to_h { |key, val| [plain(key), plain(val)] }
        else value
        end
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
          when ::NilClass, ::TrueClass, ::FalseClass, ::Float, ::String, ::Symbol, Kobako::Handle then true
          when ::Integer then MSGPACK_INT_RANGE.cover?(value)
          else false
          end
        end

        def container_representable?(value, depth)
          case value
          when ::Array then value.all? { |element| representable?(element, depth + 1) }
          when ::Hash  then value.all? { |pair| pair.all? { |member| representable?(member, depth + 1) } }
          else false
          end
        end
      end
    end
  end
end
