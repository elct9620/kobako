# frozen_string_literal: true

require_relative "row"

module Kobako
  # The benchmark that measures the current version and gates it on the
  # counts it shares with the previous release, as that release committed
  # them or, on a changed machine, as the two measure side by side in one
  # session. The rows a session runs use only kobako's public API, so the
  # previous version runs them too.
  module Bench
    # Where the registered rows live; a session loads every file here.
    ROWS = File.join(__dir__, "rows", "**", "*.rb")
    # Where the attribution tools live: rows a maintainer runs on this
    # version alone when a session's segments do not say enough. A session
    # never loads them.
    TOOLS = File.join(__dir__, "tools")

    @rows = {}

    class << self
      # Register a row from +fields+ under its +id+, the key two versions'
      # results are matched by: a renamed row is a new one.
      def row(**fields)
        row = Row.build(**fields)
        raise ArgumentError, "row #{row.id} is registered twice" if @rows.key?(row.id)

        @rows[row.id] = row
      end

      def rows = @rows.values

      def fetch_row(id)
        @rows.fetch(id) { raise ArgumentError, "no row named #{id}" }
      end

      # The file of the tool named +name+, its rows registered under
      # +"<name>/"+.
      def tool_file(name)
        file = File.join(TOOLS, "#{name}.rb")
        raise ArgumentError, "no tool named #{name}" unless File.file?(file)

        file
      end

      # The ids of the rows the loaded tool +name+ registered.
      def tool_rows(name) = @rows.keys.select { |id| id.start_with?("#{name}/") }
    end
  end
end
