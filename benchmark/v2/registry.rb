# frozen_string_literal: true

require_relative "row"

module Kobako
  module Bench
    # The benchmark that runs two versions side by side in one session and
    # gates the current one on the counts it shares with the previous. Its
    # rows use only kobako's public API, so the previous version runs them
    # too.
    module V2
      # Where the registered rows live; a session loads every file here.
      ROWS = File.join(__dir__, "rows", "**", "*.rb")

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
      end
    end
  end
end
