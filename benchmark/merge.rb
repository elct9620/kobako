# frozen_string_literal: true

module Kobako
  module Bench
    # Rows measured again, merged into the result they belong to, so a
    # change to a few rows reruns those rows alone. A merge is refused
    # unless both results come from one machine and the same builds, as
    # rows measured apart are compared only then. A rerun row replaces the
    # row of the same id, and a new row is added after the others.
    module Merge
      MACHINE = %w[cpu cores os ruby].freeze
      BUILD = %w[version wasmtime source].freeze

      module_function

      # +result+ with +rerun+'s rows in place of its own.
      def into(result, rerun)
        refuse(result, rerun)
        rows = result["rows"].to_h { |row| [row["id"], row] }
        rerun["rows"].each { |row| rows[row["id"]] = row }
        result.merge("rows" => rows.values, "gated" => result["gated"] && rerun["gated"])
      end

      def refuse(result, rerun)
        machine = MACHINE.reject { |key| result["fingerprint"][key] == rerun["fingerprint"][key] }
        raise "the rerun ran on another machine: its #{machine.join(", ")} differ" unless machine.empty?

        builds = builds(result) == builds(rerun)
        raise "the rerun measured other builds; run the whole benchmark again" unless builds
      end

      # What tells each version's build apart, by label.
      def builds(result) = result["versions"].transform_values { |build| build&.slice(*BUILD) }
    end
  end
end
