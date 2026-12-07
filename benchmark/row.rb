# frozen_string_literal: true

module Kobako
  module Bench
    # One measured row. +sandbox+ builds the Sandbox a step runs on from the
    # sample rate its execution sets; +step+ runs one step on it and answers
    # the Execution. A +fresh+ row builds a Sandbox for every step and times
    # that build as the create segment. +references+ name the plain-Ruby ways
    # of doing the same work the row's time is set against. +instructions+
    # says whether the counts gate the row. +since+ is the oldest version
    # the row runs on, +nil+ for every version from the baseline on.
    # +worker+ is +:shared+ for a row run beside the others in a warmed
    # worker, or +:alone+ for one run once in a worker of its own, its cache
    # +:primed+ or +:empty+. +iterations+ is how many steps one execution
    # times.
    #
    # A row with +quantities+ is not timed: its step measures what they name
    # itself and answers a Hash of those values, as each reference's work
    # does too, and the counts never gate it.
    #
    # A row with +minus+ measures what its step adds to another: each
    # value is the step's less the minus step's, run in turns beside it,
    # divided by +per+, the times the step repeats the part it measures.
    class Row < Data.define(:id, :title, :unit, :sandbox, :step, :fresh, :references, :quantities,
                            :instructions, :since, :worker, :cache, :iterations, :minus, :per)
      # Another way of doing the row's work: +title+ says what it is to a
      # reader of the report, +work+ does it once, and +minus+, when given,
      # is the work it is reduced by, as the row's own minus step reduces
      # the row, so both are read by one method.
      Reference = Data.define(:title, :work, :minus) do
        def initialize(title:, work:, minus: nil) = super
      end

      # The step a row's values are reduced by, on a Sandbox +sandbox+
      # builds; either left out is the row's own.
      Minus = Data.define(:sandbox, :step)

      # A value a step reports: +reading+ is how its values across steps
      # and worker starts become one, +:median+ or +:max+, and +unit+ how
      # it is shown, +:seconds+ or +:bytes+.
      Quantity = Data.define(:reading, :unit) do
        def initialize(reading:, unit:)
          Row.one_of(reading, READINGS, "reading")
          Row.one_of(unit, UNITS, "unit")
          super
        end
      end

      DEFAULTS = {
        sandbox: ->(rate) { Kobako::Sandbox.new(sample_rate: rate) },
        fresh: false, references: {}, quantities: {}, since: nil,
        worker: :shared, cache: :primed, iterations: 100, minus: nil, per: 1
      }.freeze
      WORKERS = %i[shared alone].freeze
      CACHES = %i[primed empty].freeze
      READINGS = %i[median max].freeze
      UNITS = %i[seconds bytes].freeze

      # A row from +fields+, the ones left out taking DEFAULTS. A row
      # reporting quantities is never counted, so its +instructions+
      # defaults to false and refuses true.
      def self.build(**fields)
        fields = DEFAULTS.merge(fields)
        quantities = fields[:quantities].to_h { |name, quantity| [name.to_s, Quantity.new(**quantity)] }
        instructions = fields.fetch(:instructions) { quantities.empty? }
        raise ArgumentError, "row #{fields[:id]} reports quantities and cannot be counted" if
          instructions && !quantities.empty?

        new(**fields, references: references(fields[:references]), quantities: quantities,
                      instructions: instructions, minus: minus(fields))
      end

      # A minus step only reduces a timed row measured beside the others.
      def self.minus(fields)
        return if fields[:minus].nil?
        unless fields[:quantities].empty?
          raise ArgumentError,
                "row #{fields[:id]} reports quantities and has no minus"
        end
        raise ArgumentError, "row #{fields[:id]} runs alone and has no minus" unless fields[:worker] == :shared

        Minus.new(sandbox: fields[:sandbox], step: fields[:step], **fields[:minus])
      end

      def self.references(fields)
        fields.to_h { |name, reference| [name.to_s, Reference.new(**reference)] }
      end

      def self.one_of(value, allowed, what)
        raise ArgumentError, "unknown #{what} #{value.inspect}" unless allowed.include?(value)
      end

      def initialize(**fields)
        Row.one_of(fields[:worker], WORKERS, "worker")
        Row.one_of(fields[:cache], CACHES, "cache")
        super
      end

      def alone? = worker == :alone

      def reports_quantities? = !quantities.empty?

      def paired? = !minus.nil?

      # True when a version numbered +version+ can run the row.
      def runs_on?(version)
        since.nil? || Gem::Version.new(version) >= Gem::Version.new(since)
      end
    end
  end
end
