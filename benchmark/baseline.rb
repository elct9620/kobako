# frozen_string_literal: true

require "json"

require_relative "build"
require_relative "driver"
require_relative "fingerprint"
require_relative "gate"
require_relative "merge"

module Kobako
  module Bench
    # The previous release's result, set as a session's previous side, so a
    # release is measured once and not again beside each later one. A release
    # is measured once it is out, so its result is committed after its tag and
    # the newest one committed is the previous release's. A stored result is
    # compared only on the machine that measured it: on another, or with
    # another Ruby, the two versions run side by side in one session instead.
    module Baseline
      module_function

      # The current version's +rows+, every row by default, measured alone
      # and judged against the result committed at +ref+, when it holds one;
      # the method records the commit, so a rerun is judged against the same
      # once a new result is committed.
      def session(ref = "HEAD", rows: nil)
        commit = Build.git("rev-parse", "--verify", "#{ref}^{commit}")
        stored = stored(commit)
        refuse(Fingerprint.collect, stored["fingerprint"]) if stored
        result = Driver.new(roots: { "current" => Build.current }, rows:).call
        result = result.merge("method" => result["method"].merge("baseline" => commit))
        stored ? attach(result, stored) : result
      end

      # The result committed at +ref+, or +nil+ when +ref+ has none.
      def stored(ref)
        path = "benchmark/results.json"
        JSON.parse(Build.git("show", "#{ref}:#{path}")) unless Build.git("ls-tree", "--name-only", ref, path).empty?
      end

      # +result+, measured on the current version alone, with +stored+'s
      # current side as its previous one and each row judged against it.
      def attach(result, stored)
        gated = result["gated"] && stored["gated"]
        rows = stored["rows"].to_h { |row| [row["id"], row["current"]] }
        result.merge("versions" => versions(result, stored), "gated" => gated,
                     "rows" => result["rows"].map { |row| judged(row, rows[row["id"]], gated) })
      end

      def versions(result, stored) = result["versions"].merge("previous" => stored["versions"]["current"])

      def judged(row, previous, gated)
        row.merge("previous" => previous, "gate" => Gate.verdict(previous, row["current"], gated:),
                  "note" => Gate.note(previous, row["current"]))
      end

      # Refuse a stored result whose machine is not this one's, +fingerprint+,
      # before a session measures anything it could not be judged against.
      def refuse(fingerprint, stored)
        changed = Merge::MACHINE.reject { |key| fingerprint[key] == stored[key] }
        return if changed.empty?

        raise "the stored result ran with another #{changed.join(", ")}; " \
              "rake bench:ab runs both versions side by side instead"
      end
    end
  end
end
