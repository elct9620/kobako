# frozen_string_literal: true

require_relative "table_view"

module Kobako
  module Bench
    # The machine and versions a result was measured on, as both benchmark
    # pages show them: a table of components, with any +extra+ ones after.
    module Environment
      module_function

      def section(result, extra = [])
        "## Test Environment\n\nThe values apply only to this machine and these versions.\n\n" \
          "#{TableView.table(%w[Component Version], [*components(result), *extra])}"
      end

      def components(result)
        fingerprint = result["fingerprint"]
        current = result["versions"]["current"]
        ruby = fingerprint["ruby"]
        [["Hardware", "#{fingerprint["cpu"]}, #{fingerprint["cores"]} cores"], ["Operating system", fingerprint["os"]],
         ["Ruby", ruby[/\Aruby (\S+)/, 1]], ["YJIT", ruby.include?("+YJIT") ? "on" : "off"],
         ["kobako", build(current)], ["wasmtime", current["wasmtime"]]]
      end

      def build(build) = "#{build["version"]} (`#{build["revision"][0, 9]}`)"
    end
  end
end
