# frozen_string_literal: true

require_relative "counter"
require_relative "fingerprint"
require_relative "gate"
require_relative "summary"

module Kobako
  module Bench
    # A session's result as the JSON keeps it: raw values only, formatting
    # left to the report. A session on a platform without counts reports
    # without gating; under load, each row is judged by its own samples.
    module Result
      module_function

      # +collected+ maps each version's label to what its workers reported,
      # and +method+ records how the session sampled: its starts and the
      # seconds a sample ran at least. +sources+ maps each label to the
      # digest of what its build was made from.
      def build(rows, collected, loads, method = {}, sources = {})
        builds = collected.transform_values { |side| one_build(side.builds) }
        refuse_one_bundle(builds)
        gated = gated?
        {
          "fingerprint" => Fingerprint.collect.merge("load" => loads),
          "method" => method,
          "versions" => versions(builds, sources),
          "gated" => gated,
          "rows" => rows.map { |row| merged(row, collected, gated) }
        }
      end

      # True where the platform counts instructions, the session's load
      # aside: a row measured under load is left ungated on its own.
      def gated? = !Counter.instructions.nil?

      # Each version's build as the result keeps it: no bundle path, and the
      # digest of its source.
      def versions(builds, sources)
        builds.to_h { |label, build| [label, build.except("bundle").merge("source" => sources[label])] }
      end

      # Two versions loading one native extension would gate a build
      # against itself and pass every row. The extension's path tells the
      # builds apart only on this machine, so the result keeps none.
      def refuse_one_bundle(builds)
        return unless builds["previous"] && builds["previous"]["bundle"] == builds["current"]["bundle"]

        raise "both versions loaded #{builds["current"]["bundle"]}"
      end

      # The build every start of one version loaded; two builds mean the
      # tree changed mid-session.
      def one_build(builds)
        raise "one version loaded #{builds.uniq.size} builds in one session" unless builds.uniq.size == 1

        builds.first
      end

      def merged(row, collected, gated)
        current = current_side(row, collected["current"])
        previous = previous_side(row, collected["previous"])
        {
          "id" => row.id, "previous" => previous, "current" => current,
          "references" => references(row, collected["current"].rows[row.id]),
          "gate" => Gate.verdict(previous, current, gated: gated),
          "note" => Gate.note(previous, current)
        }
      end

      # The current version failing a row is the row's own error.
      def current_side(row, side)
        samples = side.rows.fetch(row.id) { raise "the current version measured no #{row.id}" }
        failure = samples.find { |sample| sample["error"] }
        raise "#{row.id} failed: #{failure["error"]}" if failure

        Summary.of(samples, row.quantities)
      end

      # +nil+ when there is no previous version or it could not run the row.
      def previous_side(row, side)
        samples = side&.rows&.[](row.id)
        return if samples.nil? || samples.any? { |sample| sample["error"] }

        Summary.of(samples, row.quantities)
      end

      def references(row, samples)
        row.references.keys.to_h do |name|
          [name, Summary.reference(samples.map { |sample| sample["references"][name] }, row.quantities)]
        end
      end
    end
  end
end
