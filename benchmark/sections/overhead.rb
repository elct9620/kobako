# frozen_string_literal: true

module Kobako
  module Bench
    module Sections
      # The mruby VM of the guest beside CRuby running the same script, each
      # less an empty one, so neither carries what a step costs around its
      # script.
      VM = [
        Comparison.new(
          heading: "Execution Time", corner: "Script",
          text: "Each script runs in a reused Sandbox and in CRuby. " \
                "The value is the time of the script less the time of an empty script.",
          entries: [
            overhead("Loop script", "micro/vm-loop"),
            overhead("String script", "micro/vm-string"),
            overhead("`puts` of one line", "features/stdout-k100", "StringIO"),
            overhead("Raise and rescue of one exception", "features/raise-rescue-k20"),
            overhead("One Regexp match", "features/regexp-k20"),
            overhead("One `JSON.generate` of a small document", "features/json-generate-k20"),
            overhead("One `JSON.parse` of the same document", "features/json-parse-k20")
          ],
          notes: [
            "The loop script adds the squares of 20,000 numbers. " \
            "The string script changes and joins 200 lines of text.",
            "A row for one operation runs the operation K times in a script and divides the value by K.",
            "In CRuby, `puts` writes to a StringIO. CRuby runs with YJIT off.",
            "CRuby uses C extensions for Regexp and JSON, so those rows compare two implementations."
          ]
        )
      ].freeze
    end
  end
end
