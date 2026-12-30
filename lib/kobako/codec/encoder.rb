# frozen_string_literal: true

require "msgpack"

require_relative "error"
require_relative "ext_types"
require_relative "handle_walk"

module Kobako
  module Codec
    module Encoder # :nodoc:
      # Ruby's own answers, bound onto each value, since one of a subclass may
      # answer for itself before the packer refuses it.
      VALID_ENCODING = ::String.instance_method(:valid_encoding?)
      KEYS = ::Hash.instance_method(:keys)
      VALUES = ::Hash.instance_method(:values)
      private_constant :VALID_ENCODING, :KEYS, :VALUES

      # The rescue maps the two violations the factory's +BasicObject+ guard
      # does not reach: an integer outside i64..u64 (+RangeError+) and any
      # packer-internal +NoMethodError+. A String the packer cannot convert to
      # UTF-8 is named without Ruby's message, which spells its bytes: a guest
      # may read the refusal of a value it was never given.
      def self.encode(value)
        assert_encodable(value, 0)
        FACTORY.dump(value)
      rescue ::RangeError, ::NoMethodError => e
        raise UnsupportedTypeError, e.message
      rescue ::EncodingError
        raise unconvertible(value)
      end

      class << self
        private

        # Why +value+, holding a String that cannot be converted, is refused.
        # One nesting past the bound is refused for that, and one beside an
        # object with no wire form for having none, whichever is met first.
        def unconvertible(value)
          return too_deep if nests_past_bound?(value, 0)
          return UnsupportedTypeError.new("value has no wire representation") unless HandleWalk.representable?(value)

          InvalidEncodingError.new("String cannot be converted to UTF-8")
        end

        def nests_past_bound?(value, depth)
          members = case value
                    when ::Array then [*value]
                    when ::Hash then KEYS.bind_call(value) + VALUES.bind_call(value)
                    else return false
                    end
          return false if members.empty?

          depth >= MAX_NESTING_DEPTH || members.any? { |member| nests_past_bound?(member, depth + 1) }
        end

        def too_deep
          InvalidTypeError.new(
            "value nests deeper than #{MAX_NESTING_DEPTH} levels (a reference cycle necessarily does)"
          )
        end

        # Refuse what the packer takes without looking. It walks a list or map
        # in frames that carry no stack guard, so a value nesting without end,
        # as a reference cycle does, would exhaust the machine stack. It
        # writes a String tagged UTF-8 as text whatever its bytes, which the
        # guest would refuse without saying whose it was.
        def assert_encodable(value, depth)
          case value
          when ::String then raise ::EncodingError unless VALID_ENCODING.bind_call(value)
          when ::Array then assert_members_encodable([*value], depth)
          when ::Hash
            assert_members_encodable(KEYS.bind_call(value), depth)
            assert_members_encodable(VALUES.bind_call(value), depth)
          end
        end

        # Check the members of one container at +depth+, each sitting one
        # level deeper, as an Array of Ruby's own whatever held them. Members that are all numbers or all Symbols hold
        # nothing to check.
        def assert_members_encodable(members, depth)
          return if members.empty?
          raise too_deep if depth >= MAX_NESTING_DEPTH
          return if members.all?(::Numeric) || members.all?(::Symbol)

          assert_each_encodable(members, depth + 1)
        end

        # A member is matched by class rather than asked about itself, since it
        # may be a BasicObject. An answer pays for its size here, so a String
        # is checked in place and only a container costs a call.
        def assert_each_encodable(members, depth)
          members.each do |member|
            case member
            when ::String then raise ::EncodingError unless VALID_ENCODING.bind_call(member)
            when ::Array, ::Hash then assert_encodable(member, depth)
            end
          end
        end
      end
    end
  end
end
