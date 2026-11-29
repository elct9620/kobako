# frozen_string_literal: true

module Kobako
  module Bench
    module V2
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
      class Row < Data.define(:id, :title, :unit, :sandbox, :step, :fresh, :references, :instructions,
                              :since, :worker, :cache, :iterations)
        DEFAULTS = {
          sandbox: ->(rate) { Kobako::Sandbox.new(sample_rate: rate) },
          fresh: false, references: {}, instructions: true, since: nil,
          worker: :shared, cache: :primed, iterations: 100
        }.freeze
        WORKERS = %i[shared alone].freeze
        CACHES = %i[primed empty].freeze

        # A row from +fields+, the ones left out taking DEFAULTS.
        def self.build(**fields)
          row = new(**DEFAULTS, **fields)
          raise ArgumentError, "unknown worker #{row.worker.inspect}" unless WORKERS.include?(row.worker)
          raise ArgumentError, "unknown cache #{row.cache.inspect}" unless CACHES.include?(row.cache)

          row
        end

        def alone? = worker == :alone

        # True when a version numbered +version+ can run the row.
        def runs_on?(version)
          since.nil? || Gem::Version.new(version) >= Gem::Version.new(since)
        end
      end
    end
  end
end
