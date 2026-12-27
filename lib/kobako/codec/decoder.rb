# frozen_string_literal: true

require "msgpack"

require_relative "error"
require_relative "ext_types"

module Kobako
  module Codec
    module Decoder # :nodoc:
      # The block runs inside this method's rescue, so a Value Object built
      # from the decoded payload reports a broken invariant as
      # InvalidTypeError without its own Boundary.within.
      def self.decode(bytes)
        value = unpack(bytes)
        block_given? ? yield(value) : value
      # msgpack gem raises the format/type errors below; +ArgumentError+
      # covers a yielded block's Value Object invariants — a wire violation
      # too, so it maps to InvalidTypeError.
      rescue ::MessagePack::UnknownExtTypeError, ::MessagePack::MalformedFormatError,
             ::MessagePack::StackError, ::ArgumentError => e
        raise InvalidTypeError, e.message
      # +UnpackError+ is the gem's umbrella class for short-read /
      # incomplete-buffer faults; +EOFError+ covers underflow at the
      # buffer edge.
      rescue ::MessagePack::UnpackError, ::EOFError => e
        raise TruncatedInputError, e.message
      end

      class << self
        private

        # The msgpack gem bounds neither how many values it builds nor whether
        # a str is UTF-8, so the payload is judged before it builds any.
        def unpack(bytes)
          Kobako.assert_payload_buildable(bytes)
          FACTORY.load(bytes.b)
        end
      end
    end
  end
end
