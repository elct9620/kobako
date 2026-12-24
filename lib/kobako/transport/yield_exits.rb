# frozen_string_literal: true

module Kobako
  module Transport
    # The nonlocal exits by which the yields of one invocation leave a
    # Service: a block exit unwinds it, and a failure is raised to it. Both
    # are the invocation's rather than one Call's, since a Service may run a
    # block stored from an earlier Call still open. They are never another
    # invocation's: a Service may run a sandbox of its own while its block is
    # open.
    class YieldExits # :nodoc:
      def initialize
        @block_error = nil
        @traps = ObjectSpace::WeakMap.new
      end

      # Run the block up to the block exit a yield unwinds a Service with.
      # Thrown rather than raised, so the Service runs its +ensure+ and
      # cannot +rescue+ the exit.
      def catch_break(&block) = catch(self, &block)

      # Unwind the Service to the innermost #catch_break of this invocation.
      def throw_break = throw(self)

      # Only the newest BlockError is kept: a Service that rescued an earlier
      # one and yielded again has already handled it.
      def remember_block_error(error)
        @block_error = error
      end

      # Every trap is kept, as none becomes the Service's own by being
      # rescued.
      def remember_trap(error)
        @traps[error] = true
        error
      end

      # The fault +error+ answers with where it is a failure a yield raised.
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
        return ["internal", error.message] if @traps.key?(error)

        raised = @block_error
        ["block", "#{raised.class_name}: #{raised.message}"] if raised && error.equal?(raised)
      end
    end
  end
end
