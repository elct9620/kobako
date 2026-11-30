# frozen_string_literal: true

require "etc"

require_relative "counter"
require_relative "fingerprint"
require_relative "gate"
require_relative "summary"

module Kobako
  module Bench
    module V2
      # A session's result as the JSON keeps it: raw values only, formatting
      # left to the report. A session whose load rose past LOAD_LIMIT per
      # core at its start or its end, or one on a platform without counts,
      # reports without gating.
      module Result
        # With about half the cores busy, the spin between a run's caller and
        # its guest grows the instruction count by up to 5% in one direction,
        # a drift no spread between starts reveals.
        LOAD_LIMIT = 0.5

        module_function

        # +collected+ maps each version's label to what its workers reported.
        def build(rows, collected, loads)
          builds = collected.transform_values { |side| one_build(side.builds) }
          refuse_one_bundle(builds)
          gated = gated?(loads)
          {
            "fingerprint" => Fingerprint.collect.merge("load" => loads),
            "versions" => builds.transform_values { |build| build.except("bundle") },
            "gated" => gated,
            "rows" => rows.map { |row| merged(row, collected, gated) }
          }
        end

        def gated?(loads)
          !Counter.instructions.nil? && loads.all? { |load| load && load / Etc.nprocessors <= LOAD_LIMIT }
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
end
