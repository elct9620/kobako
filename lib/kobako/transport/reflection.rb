# frozen_string_literal: true

module Kobako
  module Transport
    module Reflection # :nodoc:
      # Callable gadget types whose own public methods are reflection surface
      # (+Proc#binding+ reaches +Binding#eval+, +Method#receiver+ / +#unbind+
      # hand back the underlying object) rather than Service behaviour. Only
      # CALLABLE_ALLOW is reachable on a target of these types; a bound
      # lambda stays invocable, its reflective surface does not.
      GADGET_OWNERS = [Proc, Method, UnboundMethod, Binding].freeze
      private_constant :GADGET_OWNERS

      # The sole methods reachable on a GADGET_OWNERS target: invoking it
      # (+call+ / +[]+ / +yield+) and the harmless +arity+ / +lambda?+
      # describers that aid guest-side debugging. Also the whole of what a
      # callable exposes by default, so the floor and the Exposure agree.
      CALLABLE_ALLOW = %i[call [] yield arity lambda?].freeze

      # Kernel's own reflection and dispatch, bound onto each object so a
      # forwarder or a BasicObject answers from its own method table rather
      # than through +method_missing+ / +respond_to_missing?+, for the floor,
      # the Exposure, and the call alike.
      CLASS_OF = Kernel.instance_method(:class)
      IS_A = Kernel.instance_method(:is_a?)
      SINGLETON_CLASS_OF = Kernel.instance_method(:singleton_class)
      SINGLETON_METHODS = Kernel.instance_method(:singleton_methods)
      PRIVATE_METHODS = Kernel.instance_method(:private_methods)
      RESPOND_TO = Kernel.instance_method(:respond_to?)
      PUBLIC_SEND = Kernel.instance_method(:public_send)
      SEND = BasicObject.instance_method(:__send__)

      # A class as Ruby writes it, whatever the class answers for itself.
      TO_S = Module.instance_method(:to_s)

      # The address Ruby writes an object by, as in +#<Object:0x…>+, whatever
      # follows it. Ruby pads one to sixteen digits, so a guest's own object
      # keeps the shorter one mruby writes.
      OBJECT_ADDRESS = /:0x\h{16}(?!\h)/
      private_constant :OBJECT_ADDRESS

      # The name of +error+'s class, or of the nearest class above it that has
      # one. Ruby writes a class no constant reaches by its address, as it does
      # each constant under a module like that, and where the host keeps an
      # object is not the guest's to read.
      def self.class_name_of(error)
        klass = CLASS_OF.bind_call(error) # : Class
        klass = klass.superclass || Object while TO_S.bind_call(klass).start_with?("#<")
        TO_S.bind_call(klass)
      end

      # The class of +error+ as Ruby writes it, its address included, which is
      # also what Ruby answers for the message of one raised with none.
      def self.class_text_of(error)
        TO_S.bind_call(CLASS_OF.bind_call(error))
      end

      # +text+ with each object Ruby wrote by its address left as its class.
      def self.without_addresses(text)
        text.gsub(OBJECT_ADDRESS, "")
      end

      # The reason +name+ is unreachable through +exposure+, or +nil+ when
      # the dispatch may proceed. Composes the ambient-surface floor with the
      # reference's Exposure, in that order: the Exposure only narrows and
      # can never re-open what the floor rejects.
      def self.refusal(exposure, name)
        ambient_refusal(exposure.object, name) ||
          (exposure.exposes?(name) ? nil : "method #{name.inspect} is not exposed to the guest")
      end

      # Whether +method+ is written in Ruby rather than built into the
      # platform or copied from the surface every object shares. A native
      # method has no source, and a built-in one names an +<internal:>+ file,
      # so a copy, alias or rebinding of either keeps that mark wherever it
      # is reached from.
      def self.authored?(method)
        file, = method.source_location
        !file.nil? && !file.start_with?("<internal:") && !ambient_copy?(method)
      end

      class << self
        private

        # Whether +method+ is a copy, alias or rebinding of a Ruby method
        # +Class+ inherits, such as the +name!+ alias OpenStruct makes of a
        # mixed-in +try+. The copy is owned by the class that made it, but
        # keeps the original's name and source.
        def ambient_copy?(method)
          name = method.original_name
          Class.ancestors.any? do |owner|
            (owner.method_defined?(name, false) || owner.private_method_defined?(name, false)) &&
              owner.instance_method(name).source_location == method.source_location
          end
        end

        # Guard against ambient reflection methods. A public method whose
        # owner +Class+ inherits or a GADGET_OWNERS module — or a singleton
        # class, the owner of every class-level method (+File.popen+ /
        # +Kernel.system+, unreachable via any fixed core-module list) — is
        # rejected, except CALLABLE_ALLOW on a gadget target (a bound lambda
        # stays invocable). A name with no concrete public method is allowed
        # only when the target opts into it via +respond_to?+ (dynamic
        # +method_missing+ Services), since the dangerous methods are all
        # concretely defined and therefore never reach that branch.
        #
        # +method_missing+ named explicitly is refused whatever its owner:
        # it is Ruby's dynamic-dispatch hook, and a public override (a
        # +Delegator+) binds and calls the private method the guest passes as
        # its first argument (+Kernel#system+). A dynamic +method_missing+
        # Service is untouched — the guest reaches it by the virtual name,
        # which resolves through the +respond_to?+ opt-in, never by naming
        # +method_missing+.
        #
        # A public method must also be authored, so a Service narrowing itself
        # never reaches a built-in or ambient method by a copy, alias or
        # rebinding an owner check cannot see; a non-public one is never
        # reached through a dynamic opt-in either.
        #
        # A name with no method never reaches +instance_method+, which would
        # keep a guest-chosen name as a Symbol for the life of the process.
        def ambient_refusal(target, name)
          return service_refusal(name) if name == :method_missing

          klass = lookup_class(target)
          return public_method_refusal(target, name, klass) if klass.public_method_defined?(name)
          return "no public method #{name.inspect} on target" unless RESPOND_TO.bind_call(target, name)
          return service_refusal(name) if klass.method_defined?(name) || klass.private_method_defined?(name)

          owner_refusal(target, name, klass)
        end

        def public_method_refusal(target, name, klass)
          method = klass.instance_method(name)
          owner_refusal(target, name, method.owner) ||
            (authored_for?(target, name, method, klass) ? nil : service_refusal(name))
        end

        # A bound callable keeps its callable names and a record its member
        # readers, though the platform defines both.
        def authored_for?(target, name, method, klass)
          return true if Reflection.authored?(method)
          return true if GADGET_OWNERS.include?(method.owner) && CALLABLE_ALLOW.include?(name)

          (klass <= Struct || klass <= Data) && target.members.include?(name)
        end

        def service_refusal(name)
          "method #{name.inspect} is not a Service method"
        end

        def owner_refusal(target, name, owner)
          return nil unless ambient_owner?(owner, target)
          return nil if GADGET_OWNERS.include?(owner) && CALLABLE_ALLOW.include?(name)

          service_refusal(name)
        end

        # The class a method lookup on +target+ starts at. A plain object's
        # singleton class is taken only when it already holds a public
        # method, since asking for it otherwise would create one.
        def lookup_class(target)
          return SINGLETON_CLASS_OF.bind_call(target) if module?(target) || SINGLETON_METHODS.bind_call(target).any?

          CLASS_OF.bind_call(target)
        end

        def module?(target)
          IS_A.bind_call(target, Module)
        end

        # Whatever +Class+ inherits is surface every object shares rather
        # than Service behaviour: the reflection +BasicObject+ through +Class+
        # define (+send+ pivots into +Kernel#eval+, a host RCE), and every
        # module a library mixes into them, such as a +try+ dispatching by
        # name or a +to_json+ dumping instance variables. A plain object's
        # own singleton method (+def obj.x+) stays reachable, since only a
        # Module target counts its singleton class as ambient.
        def ambient_owner?(owner, target)
          owner >= Class ||
            GADGET_OWNERS.include?(owner) ||
            (module?(target) && owner.singleton_class?)
        end
      end
    end
  end
end
