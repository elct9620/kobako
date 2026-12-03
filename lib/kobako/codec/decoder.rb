# frozen_string_literal: true

require "msgpack"

require_relative "error"
require_relative "ext_types"
require_relative "boundary"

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

        def unpack(bytes)
          ValueBudget.assert_within(bytes, MAX_PAYLOAD_VALUES)
          value = FACTORY.load(bytes.b)
          validate_utf8(value)
          value
        # Interning a Symbol whose name is not UTF-8.
        rescue ::EncodingError
          raise InvalidEncodingError, "Symbol payload is not valid UTF-8"
        end

        # +str+ family payloads must be UTF-8, since a sender carries bytes
        # that are not UTF-8 as +bin+. The msgpack gem returns UTF-8-tagged
        # Strings for the str family but does not validate the bytes; +bin+
        # family decodes to ASCII-8BIT. Walk the tree once and reject invalid
        # UTF-8 in any str-typed leaf via Boundary.assert_utf8.
        def validate_utf8(value)
          case value
          when String then Boundary.assert_utf8(value, "str payload") if value.encoding == Encoding::UTF_8
          when Array  then value.each { |v| validate_utf8(v) }
          when Hash
            value.each do |key, val|
              validate_utf8(key)
              validate_utf8(val)
            end
          end
        end
      end
    end
  end
end
