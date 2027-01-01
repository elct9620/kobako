# frozen_string_literal: true

module Parity
  # Stub receivers built from a scenario method-set, shared by bound
  # Services, Extension backends, and a per-invocation +ctx.bind+
  # override. The Rust runner's AnswersFromScenario interprets the same tags.
  module Stubs
    # The closed stub-behavior set, one builder per tag.
    # +echo_positional+ takes no keyword arguments on purpose — kwargs
    # on the wire must fail its parameter binding; +yield_each+ yields
    # each positional argument and returns the array of block results;
    # +yield_all+ does so past any that fails, then lets the first failure
    # go; +yield_sized+ yields a String of +size+ bytes the host makes;
    # +opaque+ hands back the same labeled non-wire object on every
    # call so identity is observable, and +read_label+ reads it off a
    # (possibly Array-nested) restored argument.
    BODIES = {
      "echo" => ->(_behavior) { ->(arg = nil, *, **) { arg } },
      "echo_positional" => ->(_behavior) { ->(arg = nil) { arg } },
      "value" => lambda { |behavior|
        constant = ValueTags.untag(behavior.fetch(:value))
        ->(*, **) { constant }
      },
      "raise" => lambda { |behavior|
        message = behavior.fetch(:message, "stub failure")
        ->(*, **) { raise message }
      },
      "yield_each" => ->(_behavior) { ->(*args, **, &blk) { args.map { |arg| blk.call(arg) } } },
      "yield_all" => ->(_behavior) { ->(*args, **, &blk) { Stubs.yield_all(args, blk) } },
      "yield_sized" => ->(behavior) { ->(*, **, &blk) { blk.call("x" * behavior.fetch(:size)) } },
      "opaque" => lambda { |behavior|
        constant = AnswersLabel.new(behavior.fetch(:label))
        ->(*, **) { constant }
      },
      "read_label" => lambda { |_behavior|
        lambda { |arg, *, **|
          arg = arg.first while arg.is_a?(Array)
          arg.label
        }
      },
      "counter" => lambda { |_behavior|
        count = 0
        ->(*, **) { count += 1 }
      }
    }.freeze

    def self.build(methods, surface = nil)
      stub = Object.new
      (methods || {}).each do |name, behavior|
        stub.define_singleton_method(name, &body(behavior))
      end
      narrow_guest_surface(stub, surface) if surface
      stub
    end

    # +surface+ is a service's optional +exposed+ list, the scenario's
    # +respond_to_guest?+ narrowing: the predicate is defined private,
    # so the guest can never dispatch to it.
    def self.narrow_guest_surface(stub, surface)
      names = surface.map(&:to_s)
      stub.define_singleton_method(:respond_to_guest?) { |name| names.include?(name.to_s) }
      stub.singleton_class.class_eval { private :respond_to_guest? }
    end

    def self.yield_all(args, block)
      failures = []
      results = args.map do |arg|
        block.call(arg)
      rescue Kobako::BlockError => e
        failures << e
      end
      raise failures.first if failures.any?

      results
    end

    def self.body(behavior)
      builder = BODIES.fetch(behavior.fetch(:behavior)) do
        raise ArgumentError, "unknown stub behavior: #{behavior.inspect}"
      end
      builder.call(behavior)
    end

    private_class_method :narrow_guest_surface, :body
  end
end
