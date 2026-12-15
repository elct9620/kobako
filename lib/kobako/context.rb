# frozen_string_literal: true

require_relative "errors"
require_relative "unresolved"
require_relative "settlement"
require_relative "subscribers"
require_relative "transport"
require_relative "catalog"

module Kobako
  # One invocation, as the block given to Sandbox#eval, Sandbox#run, or
  # Sandbox#open sees it. The block runs before the guest does, so it can
  # choose the objects this invocation alone reaches:
  #
  #   sandbox.eval("Req::Current.user_id") { |ctx| ctx.bind("Req::Current", request) }
  class Context
    def initialize(runtime:, services:, extensions:, grants:, preamble:) # :nodoc:
      @runtime = runtime
      @services = services
      @extensions = extensions
      @replacements = Catalog::Replacements.new(grants)
      @preamble = preamble
      @extension_exposures = {} # : Hash[String, Transport::Exposure]
      @overrides = {} # : Hash[String, Transport::Exposure]
      @handles = Catalog::Handles.new
    end

    # Use +object+ for the Service at +path+ during this invocation only,
    # filling a fillable Service or shadowing a bound one. Returns +self+.
    #
    # Raises TypeError for a +path+ neither a Symbol nor a String, and
    # ArgumentError when +path+ was never bound on the Sandbox, or when called
    # after the block has returned.
    def bind(path, object)
      refuse_once_spent(:bind)

      key = Kobako.to_name(path, "bind path")
      raise ArgumentError, "cannot override undeclared path #{key.inspect}" unless @services.bound?(key)

      @overrides[key] = Transport::Exposure.of(object)
      self
    end

    # Use +filesystem+ for the mount at +at+ during this invocation only,
    # with its own +access+ and block, as Sandbox#mount takes them. Returns
    # +self+.
    #
    # Raises TypeError for a path that is no String or something other than
    # a Filesystem, and ArgumentError when nothing was mounted at +at+ on the
    # Sandbox, for a malformed path or an unknown access, or when called
    # after the block has returned.
    def mount(at, filesystem, access: :read, &policy)
      refuse_once_spent(:mount)

      @replacements.replace(Catalog::Mount.new(at: at, access: access, filesystem: filesystem, policy: policy),
                            "cannot override unmounted path #{at.inspect}")
      self
    end

    # Use +entry+ for the egress entry named +name+ during this invocation
    # only, built and added to as Sandbox#egress takes them; it may reach more
    # than the Sandbox's own. Returns +self+.
    #
    # Raises TypeError for a +name+ neither a Symbol nor a String, and
    # ArgumentError when +name+ was never given on the Sandbox, or when called
    # after the block has returned.
    def egress(name, entry = nil, &builder)
      refuse_once_spent(:egress)

      @replacements.replace(Catalog::Egress.new(name: name, entry: entry, &builder),
                            "cannot override undeclared egress entry #{name.to_s.inspect}")
      self
    end

    # A fillable left unfilled raises like an unbound path, so the guest's
    # call fails closed instead of reaching the sentinel.
    def lookup(path) # :nodoc:
      key = path.to_s
      exposure = @overrides.fetch(key) { @extension_exposures.fetch(key) { @services.lookup(path) } }
      raise KeyError, "service #{path} is declared but unresolved this invocation" if Unresolved.equal?(exposure.object)

      exposure
    end

    # +subscribers+ is who this sampled run's trace reaches, or +nil+ for a
    # run left out of the sample, which records nothing. +content+ is
    # whether a recorded run keeps what it carries.
    def eval(code, subscribers, content, &block) # :nodoc:
      prepare(&block)
      invoke(:eval, subscribers) do |on_held|
        @runtime.eval(dispatch_handler, on_held, [!subscribers.nil?, content], setup, code.b)
      end
    end

    def run(request, subscribers, content, &block) # :nodoc:
      prepare(&block)
      invoke(:run, subscribers, entrypoint: request.entrypoint) do |on_held|
        @runtime.run(dispatch_handler, on_held, [!subscribers.nil?, content], setup, request.entrypoint.to_s,
                     request.encode_payload(@handles))
      end
    end

    # Collect the block's overrides and resolve the Extension backends on the
    # caller's Thread, before the guest runs, beside it for a process. A
    # provider that raises propagates unwrapped and leaves the guest unrun.
    def prepare(&block) # :nodoc:
      collect_overrides(&block) if block
      @extension_exposures = @extensions.resolve.transform_values { |object| Transport::Exposure.of(object) }
    end

    # Run the guest as a process from +argv+. +ends+ holds the guest's end of
    # each standard stream's pipe, which the run takes and closes, or +nil+
    # for none, and +piped_outputs+ names the outputs read through a pipe,
    # which capture nothing.
    def open(argv, ends, piped_outputs, subscribers, content) # :nodoc:
      invoke(:open, subscribers, piped_outputs: piped_outputs) do |on_held|
        @runtime.main(dispatch_handler, on_held, [!subscribers.nil?, content], setup, argv, ends)
      end
    end

    private

    # Refuse the override +name+ once the block has returned.
    def refuse_once_spent(name)
      return unless @spent

      raise ArgumentError, "Kobako::Context is spent; ctx.#{name} is only valid inside the #eval, #run, or #open block"
    end

    # What the Runtime builds the invocation from: the Preamble's parts,
    # then this invocation's Mounts and egress entries.
    def setup
      paths, snippets, flags = @preamble
      mounts, egresses = @replacements.entries
      [paths, snippets, flags, mounts, egresses]
    end

    # The Context is spent once the block returns, so a captured +ctx+ used
    # later raises. A block that raises propagates before the guest drives,
    # so the guest never runs and no Execution is produced.
    def collect_overrides
      yield self
    ensure
      @spent = true
    end

    # Handed to the Runtime as a call argument, so the Runtime holds no
    # dispatch state and the Proc stays GC-rooted for the synchronous call.
    # Built once per invocation, so every Call it answers shares one
    # BlockFailure.
    def dispatch_handler
      failure = Transport::BlockFailure.new
      lambda do |target, method_name, block_given, payload, guest_yielder|
        call = Transport::Call.new(target: target, method_name: method_name,
                                   block_given: block_given, payload: payload)
        Transport::Dispatcher.dispatch(call, self, @handles, failure, guest_yielder)
      end
    end

    # A run the host app ended from a callback, by raising or throwing, never
    # returns its Snapshot, so the runtime hands it here, with its trace,
    # once the run has ended and before what ended it is raised again.
    def held_emitter(verb, subscribers, piped_outputs)
      lambda do |snapshot, trace, exception|
        settlement = Settlement.new(snapshot, trace, @handles, verb, piped_outputs: piped_outputs)
        execution = settlement.execution(nil, failed: true)
        Subscribers.emit_held(subscribers, execution, exception)
      end
    end

    # A could-not-start fault ran no invocation at all, so it carries no
    # Execution, reaches no subscriber, and gains only the verb prefix.
    def invoke(verb, subscribers, entrypoint: nil, piped_outputs: [])
      begin
        snapshot, trace = yield(subscribers && held_emitter(verb, subscribers, piped_outputs))
      rescue Kobako::TrapError => e
        Settlement.raise_with_verb(e, verb)
      end
      settlement = Settlement.new(snapshot, trace, @handles, verb, piped_outputs: piped_outputs)
      Subscribers.observe(subscribers) { settlement.settle(entrypoint) }
    end
  end
end
