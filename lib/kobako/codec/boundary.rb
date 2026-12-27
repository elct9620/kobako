# frozen_string_literal: true

require_relative "error"

module Kobako
  module Codec
    # What the codec refuses as it reads a value off the wire, each refusal
    # raised as a Codec error.
    module Boundary # :nodoc:
      # Only for a value object built outside a Decoder.decode block, whose
      # rescue already maps the same way; a host-layer +ArgumentError+
      # elsewhere should propagate unchanged.
      def self.within
        yield
      rescue ::ArgumentError => e
        raise InvalidTypeError, e.message
      end
    end
  end
end
