# frozen_string_literal: true

require_relative "../codec"
require_relative "../errors"
require_relative "../payload"
require_relative "call"
require_relative "error"
require_relative "reflection"
require_relative "yield_exits"
require_relative "yielder"

module Kobako
  module Transport
    # Answers a routed Call with one arm per Reply variant:
    # +[:ok, body, nil, nil, nil]+, +[:fault, message, fault_type, seq,
    # exception]+, or +[:break, "", nil, nil, nil]+ — a block exit the guest
    # kept carries nothing. A +block+ fault's +seq+ is the yield that failed.
    # It never raises, so every failure reaches the guest as a fault. The
    # fault's +exception+ is the +[class, message]+ the host records of it;
    # it stays on the host, since the wire's fault names no class.
    module Dispatcher # :nodoc:
      class UndefinedTargetError < StandardError; end # :nodoc:

      class UnreadableRequestError < Kobako::Codec::Error; end # :nodoc:

      # The category each failure answering with its message alone takes,
      # keyed by the class raised and ordered most specific first. kobako's
      # own refusals are worded so none reads as a Service's exception, and
      # +ArgumentError+, raised by a Service and by a call that will not
      # bind alike, is named by +argument+ already. A class absent here is
      # the Service's own exception, which answers under +runtime+ wearing
      # the +<class>: <message>+ shape that names it.
      #
      # +Kobako::Codec::Error+ is the floor rather than a path of its own:
      # a codec fault reaching the boundary unnamed is the exchange failing,
      # and must not be dressed as something a Service raised.
      BARE_FAULTS = {
        HandleExhaustedError => "internal",
        UndefinedTargetError => "undefined",
        ArgumentError => "argument",
        YieldValueError => "runtime",
        UnsupportedError => "runtime",
        Kobako::Codec::Error => "internal",
        Kobako::SandboxError => "runtime"
      }.freeze
      private_constant :BARE_FAULTS

      # The class the host records for each failure that is kobako's own
      # rather than the Service's: the one the guest reads it under, since
      # the class raised here is known to nobody outside.
      RECORDED_CLASSES = {
        UndefinedTargetError => NoServiceError,
        Kobako::Codec::Error => Error
      }.freeze
      private_constant :RECORDED_CLASSES

      # The per-invocation state arrives as arguments so the Dispatcher
      # stays stateless and neither the resolver nor the Context publishes
      # accessors for it.
      def self.dispatch(call, resolver, handles, exits, guest_yielder)
        yielder = Yielder.new(guest_yielder, handles, exits) if call.block_given
        exits.catch_break { return [:ok, encode_ok(run(call, resolver, handles, yielder), handles), nil, nil, nil] }
        [:break, "", nil, nil, nil] # : Kobako::Transport::answer
      # StandardError is the boundary by intent: a Service method's
      # application fault folds into a guest-rescuable fault, while a
      # host-process failure (NoMemoryError, SignalException, a bare Exception)
      # stays uncaught and traps the invocation rather than being masked as a
      # rescuable fault.
      rescue StandardError => e
        [:fault, *fault_of(e, exits), exception_of(e)] # : Kobako::Transport::answer
      end

      class << self
        private

        # Routing reads only the target and the method, so a dispatch that
        # cannot route answers before its arguments are read.
        def run(call, resolver, handles, yielder)
          exposure = resolve_target(call.target, resolver, handles)
          reject_unreachable(exposure, call.method_name.to_sym)
          arguments, carried_handle = decode_arguments(call.payload)
          args, kwargs = resolve_call_args(arguments, handles, carried_handle)
          invoke(exposure, call.method_name, args, kwargs, yielder)
        end

        # A codec fault here is a request that never became a call, restated
        # so it cannot read as an unwritable reply.
        def decode_arguments(payload)
          Kobako::Codec.track_handles { Payload::Arguments.decode(payload) }
        rescue Kobako::Codec::Error => e
          raise UnreadableRequestError, "Sandbox could not read the request: #{e.message}"
        end

        def resolve_call_args(arguments, handles, carried_handle)
          return [arguments.args, arguments.kwargs] unless carried_handle

          [arguments.args.map { |v| resolve_arg(v, handles) },
           arguments.kwargs.transform_values { |v| resolve_arg(v, handles) }]
        end

        # The class prefix marks a Service's own exception that its category
        # does not name: it is the +<class>: <message>+ shape a Host App is
        # told to keep secrets out of, so wearing it says the Service raised.
        #
        # A yield's failure is not the Service's to report at all, so what the
        # Yielder raised is asked first.
        def fault_of(error, exits)
          type, message, seq = exits.fault_of(error)
          return fault(type, message, seq) if type && message

          name = to_utf8(Reflection.class_name_of(error))
          message = message_of(error, name)
          bare = BARE_FAULTS.find { |klass, _| error.is_a?(klass) }
          return fault(bare.last, message || name) if bare

          fault("runtime", [name, message].compact.join(": "))
        end

        # The exception the host records of +error+.
        def exception_of(error)
          _, recorded_class = RECORDED_CLASSES.find { |klass, _| error.is_a?(klass) }
          recorded_class ? recorded_class.new(error.message) : error
        end

        # What +error+ says, in UTF-8 before anything is joined to it, or nil
        # where a Service's own #message raises: its class is then all there
        # is to report, as Ruby prints one it cannot ask. Wherever it says its
        # class, as one raised with no message does alone, it says +name+, the
        # class as the guest is told it. Any other object it holds loses its
        # address, which would tell the guest where the host keeps its memory.
        def message_of(error, name)
          text = to_utf8(error.message.to_s).gsub(to_utf8(Reflection.class_text_of(error))) { name }
          Reflection.without_addresses(text)
        rescue StandardError
          nil
        end

        def invoke(exposure, method, args, kwargs, yielder)
          block = yielder&.to_proc # : (^(*untyped) -> untyped)?
          Reflection::PUBLIC_SEND.bind_call(exposure.object, method.to_sym, *args, **kwargs, &block)
        end

        # Both the ambient-surface floor and the reference's Exposure answer
        # through Reflection, so a rejected name discloses nothing about
        # which of the two refused.
        def reject_unreachable(exposure, name)
          reason = Reflection.refusal(exposure, name)
          raise UndefinedTargetError, reason if reason
        end

        def resolve_arg(value, handles)
          Kobako::Codec::HandleWalk.deep_restore(value, handles)
        rescue Kobako::SandboxError => e
          raise UndefinedTargetError, e.message
        end

        # The envelope already discriminated the two target forms, a path and
        # a Handle id.
        def resolve_target(target, resolver, handles)
          target.is_a?(String) ? resolver.lookup(target) : handles.exposure(target)
        rescue KeyError, Kobako::SandboxError => e
          raise UndefinedTargetError, e.message
        end

        # A value with no wire form goes back as a Capability Handle. Any
        # other codec fault is the answer failing to encode, which only the
        # Service can change — so it is named here, where the direction is
        # known, instead of falling to the boundary's codec floor.
        def encode_ok(value, handles)
          Kobako::Codec::Encoder.encode(value)
        rescue Kobako::Codec::UnsupportedTypeError
          encode_ok(handles.alloc(value), handles)
        rescue Kobako::Codec::Error => e
          raise Kobako::SandboxError, "Sandbox could not write the Service's answer: #{e.message}"
        end

        def fault(type, message, seq = nil)
          [to_utf8(message), type, seq] # : [String, String, Integer?]
        end

        # Ruby core builds some exception messages as ASCII-8BIT (the arity
        # ArgumentError, for one), and the envelope requires UTF-8 of the
        # text it carries. An encoding Ruby has no converter from, as UTF-7,
        # keeps what of it reads as ASCII.
        def to_utf8(text)
          text.encode(Encoding::UTF_8, invalid: :replace, undef: :replace)
        rescue Encoding::ConverterNotFoundError
          text.b.encode(Encoding::UTF_8, invalid: :replace, undef: :replace)
        end
      end
    end
  end
end
