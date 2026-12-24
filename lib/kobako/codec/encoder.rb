# frozen_string_literal: true

require "msgpack"

require_relative "error"
require_relative "ext_types"

module Kobako
  module Codec
    module Encoder # :nodoc:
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
        raise InvalidEncodingError, "String cannot be converted to UTF-8"
      end

      class << self
        private

        # Refuse what the packer takes without looking. It walks a list or map
        # in frames that carry no stack guard, so a value nesting without end,
        # as a reference cycle does, would exhaust the machine stack. It
        # writes a String tagged UTF-8 as text whatever its bytes, which the
        # guest would refuse without saying whose it was.
        def assert_encodable(value, depth)
          case value
          when ::String then raise ::EncodingError unless value.valid_encoding?
          when ::Array then assert_members_encodable(value, depth)
          when ::Hash
            assert_members_encodable(value.keys, depth)
            assert_members_encodable(value.values, depth)
          end
        end

        # Check the members of one container at +depth+, each sitting one
        # level deeper. A member is matched by class rather than asked about
        # itself, since it may be a BasicObject, and members that are all
        # numbers or all Symbols hold nothing to check.
        def assert_members_encodable(members, depth)
          return if members.empty?
          if depth >= MAX_NESTING_DEPTH
            raise InvalidTypeError,
                  "value nests deeper than #{MAX_NESTING_DEPTH} levels (a reference cycle necessarily does)"
          end
          return if members.all?(::Numeric) || members.all?(::Symbol)

          members.each { |member| assert_encodable(member, depth + 1) }
        end
      end
    end
  end
end
