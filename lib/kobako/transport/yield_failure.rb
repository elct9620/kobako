# frozen_string_literal: true

module Kobako
  module Transport
    # The newest failure a yield raised to a Service during one invocation,
    # whichever open Call carried the block: a Service may run a block stored
    # from an earlier Call, and its failure is still not the Service's own.
    class YieldFailure # :nodoc:
      def initialize
        @raised = nil
      end

      # Only the newest is kept: a Service that rescued an earlier one and
      # yielded again has already handled it.
      def remember(error)
        @raised = error
      end

      # The fault +error+ answers with where it is the failure a yield raised.
      # A guest block's own raise answers as the block's, and an exchange that
      # carried no outcome of the block answers as nobody's. It is +nil+ for
      # any other error, which is the Service's to report.
      #
      # Identity rather than class: a Service that rescued the yield's failure
      # and raised its own has reported something else, and the guest must hear
      # about that instead. A Service's own nested run may raise a TrapError
      # too.
      #
      # The class travels with a block's message because not every block
      # failure is an exception the guest holds — a block value the guest
      # refused has a class to raise under and no object to continue.
      def fault_of(error)
        raised = @raised
        return if raised.nil? || !error.equal?(raised)
        return ["internal", raised.message] unless raised.is_a?(BlockError)

        ["block", "#{raised.class_name}: #{raised.message}"]
      end
    end
  end
end
