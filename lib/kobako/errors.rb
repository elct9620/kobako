# frozen_string_literal: true

module Kobako
  # Every Sandbox#eval or #run, and the waiter of every #open, that reaches
  # the guest answers, or raises exactly one of TrapError, SandboxError, or
  # ServiceError. SetupError arises outside any invocation. A mistake in a call
  # raises the TypeError, ArgumentError, RangeError, or FrozenError a CRuby
  # core method raises for it.

  # The base of every failure a run or a setup meets.
  class Error < StandardError; end

  module Recordable # :nodoc:
    attr_reader :execution

    def with_execution(execution) # :nodoc:
      @execution = execution
      self
    end
  end

  # The engine stopped the guest: a trap, a cap reached, or an outcome that
  # could not be read. Or the host could not start it, out of threads, address
  # space, or descriptors. The next invocation on the same Sandbox runs as usual.
  # +execution+ is the failed run's Execution, so a rescue reads its captures
  # and usage as a successful caller would; it is +nil+ when the failure came
  # before the guest ran.
  class TrapError < Error
    include Recordable
  end

  # The invocation ran past its +timeout+.
  class TimeoutError < TrapError; end

  # The invocation's guest ran past its +cpu_timeout+, however long the whole
  # run took.
  class CpuTimeoutError < TimeoutError; end

  # The invocation grew guest memory past its +memory_limit+.
  class MemoryLimitError < TrapError; end

  # A Sandbox could not be built: the Guest Binary is unreadable or not a
  # valid module, the runtime failed to start, or it provides less isolation
  # than +profile+ asks for.
  class SetupError < Error; end

  # The Guest Binary is missing at +wasm_path+.
  class GuestBinaryNotFoundError < SetupError; end

  module Diagnosable # :nodoc:
    attr_reader :origin, :class_name, :backtrace_lines

    def initialize(message, origin: nil, class_name: nil, backtrace_lines: nil) # :nodoc:
      super(message)
      @origin = origin
      @class_name = class_name
      @backtrace_lines = backtrace_lines
    end
  end

  # The guest failed: the script raised or did not compile, the Guest Binary
  # could not start the run, a nested Mount stood nowhere Linux would place
  # it, or what it produced could not be read.
  # +origin+ (<tt>"sandbox"</tt> or <tt>"service"</tt>), +class_name+ and
  # +backtrace_lines+ say where it came from, which class raised it, and its
  # backtrace. +execution+ is the failed run's Execution, as on TrapError.
  class SandboxError < Error
    include Diagnosable
    include Recordable
  end

  # A Service call failed and the guest left it unrescued. It carries
  # +origin+, +class_name+, +backtrace_lines+ and +execution+ as SandboxError does.
  class ServiceError < Error
    include Diagnosable
    include Recordable
  end

  # The call reached no Service method: nothing is bound there, the Handle
  # is not live, or the guest may not call that method. The causes look the
  # same on purpose, so a target discloses nothing about what it defines.
  class NoServiceError < ServiceError; end

  # The Service method refused its arguments: the call would not bind, or
  # the method raised +ArgumentError+ over what it was given.
  class ServiceArgumentError < ServiceError; end

  # Raised at a Service's +yield+ when the guest block raised; rescue it as
  # you would the block's own exception. Left unrescued, the guest sees its
  # own exception again, so it never reaches the Host App.
  class BlockError < Error
    include Diagnosable
  end

  # Raised at a Service's +yield+ when an argument cannot cross to the guest,
  # so the block never ran. Left unrescued, the Service call fails.
  class YieldValueError < Error; end

  # Raised at a Service's +yield+ when the guest supports no block, so the
  # block never ran. Left unrescued, the Service call fails.
  class UnsupportedError < Error; end

  # One invocation issued more than the 1,000,000 Handles it may hold.
  class HandleExhaustedError < SandboxError; end

  # A <tt>preload(binary:)</tt> snippet failed to load. Bytecode that loads
  # and then raises is a plain SandboxError.
  class BytecodeError < SandboxError; end

  # The Guest Binary does not support a flag the Sandbox set, so no script
  # ran. Retrying without the flag, or on a Guest Binary that supports it,
  # can succeed.
  class UnsupportedFlagError < SandboxError; end

  # The guest ended its own process, as +exit!+ does, instead of answering a
  # value. +status+ is the status it gave. Sandbox#open reads it as the
  # process's status rather than raising it.
  class ExitError < SandboxError
    attr_reader :status

    def initialize(message, status:, **) # :nodoc:
      super(message, **)
      @status = status
    end
  end

  # Sandbox#run named no top-level constant.
  class UndefinedEntrypointError < SandboxError
    # The constant asked for, and the ones the preloaded snippets define.
    attr_reader :name, :available

    def initialize(message, name: nil, available: [], **) # :nodoc:
      super(message, **)
      @name = name
      @available = available
    end
  end
end
