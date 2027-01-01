# frozen_string_literal: true

module Kobako
  module Bench
    # How the pages lay the rows out, as benchstat projects results into a
    # table: each table holds one quantity, which its +text+ names, its
    # rows run along one dimension and its columns along another, the one
    # the table compares, and any further dimension is a table of its own.
    # A kobako value carries its spread in its own cell, so no column is
    # spent on it.
    #
    # The README, for an agent framework's author choosing a sandbox, opens
    # with a Glance at the figures that decide it, then sets kobako
    # beside process isolation, and the guest's VM alone beside CRuby, as a
    # run with no isolation is no choice of sandbox; a value with no
    # counterpart is set beside the previous release. Its text follows
    # ASD-STE100: each table's +text+ describes what runs and what is
    # measured, and its +notes+, after the table, explain how to read it.
    # The results page, for kobako's maintainers, lists every reading by
    # Group, each a part of kobako, so each can be followed from release to
    # release.
    #
    # A Matrix crosses its rows with its columns, every cell a value taken
    # from a row's result: kobako's own when its source is +nil+, a
    # reference's otherwise, of the quantity its column names unless the
    # cell names its own. A Matrix without a heading sits under its Group's.
    # An Overhead sets each workload in kobako beside the same work
    # elsewhere, named by what does it there, as CRuby or a forked child.
    module Sections
      Cell = Data.define(:row, :source, :quantity)
      Matrix = Data.define(:heading, :text, :corner, :columns, :rows, :notes)
      Overhead = Data.define(:workload, :row, :reference, :quantity, :against)
      # Overhead entries of one quantity, their rows along +corner+,
      # described before their table and explained after it.
      Comparison = Data.define(:heading, :text, :corner, :entries, :notes)
      Group = Data.define(:heading, :text, :tables)
      # The summary: a line per measure, a Figure per column or +nil+ where
      # that setup has no such measure, and Sentences after the table.
      Glance = Data.define(:corner, :columns, :lines, :notes)
      # A sentence of the summary, its +figures+ filling its +text+ by name.
      Sentence = Data.define(:text, :figures)
      # One value a sentence quotes: kobako's own when +source+ is +nil+.
      Figure = Data.define(:row, :source, :quantity)
      # One figure over another.
      Ratio = Data.define(:over, :under)

      TIME = "time"
      # The quantities read as time: a row's mean step, two percentiles of
      # its steps, and the segments of its sampled runs.
      PERCENTILES = %w[p50 p99].freeze
      SEGMENTS = %w[setup guest service wait].freeze
      TIMES = [TIME, *PERCENTILES, *SEGMENTS].freeze
      STEP = "headline/h1-code-mode-step"
      IDLE = "headline/h3-idle-1000"
      RUNAWAY = "headline/h4-runaway-loop"
      PARALLEL = "headline/h3-parallel-compute-release"
      PARALLEL_TOOLS = "headline/h3-parallel-tool-calls-release"
      # The numbers of sessions and Sandboxes kept at once.
      COUNTS = [10, 100, 1000].freeze
      # The String sizes an argument and a result cross the boundary at.
      PAYLOADS = { "64b" => "64 B", "1kib" => "1 KiB", "64kib" => "64 KiB",
                   "1mib-less-1kib" => "1 MiB less 1 KiB" }.freeze
      # The types of element an Array crosses the boundary with.
      ELEMENTS = { "integers" => "Integer", "strings" => "8 B String", "symbols" => "Symbol" }.freeze

      module_function

      def cell(row, source = nil, quantity = nil) = Cell.new(row:, source:, quantity:)

      # A table of one column, +column+ naming kobako's +quantity+, a line
      # for each label of +entries+ mapped to its row id, or to a Cell
      # reading another quantity; +corner+ names what the lines vary in.
      def list(text, corner, column, entries, quantity = TIME)
        Matrix.new(heading: nil, text:, corner:, columns: { column => quantity },
                   rows: entries.transform_values { |id| { column => id.is_a?(Cell) ? id : cell(id) } }, notes: [])
      end

      # A table crossing the labels of +lines+ with those of +columns+, both
      # mapped to the keys the block turns into a row id, or +nil+ where
      # nothing was measured; every cell reads kobako's +quantity+.
      def grid(text, corner, lines, columns, quantity = TIME)
        Matrix.new(heading: nil, text:, corner:, columns: columns.transform_values { quantity },
                   rows: lines.transform_values do |line|
                     columns.transform_values { |column| (id = yield(line, column)) && cell(id) }.compact
                   end,
                   notes: [])
      end

      def figure(row, source = nil, quantity = TIME) = Figure.new(row:, source:, quantity:)

      def overhead(workload, row, reference = "CRuby", quantity = TIME, against: "CRuby")
        Overhead.new(workload:, row:, reference:, quantity:, against:)
      end

      # +count+ waiting sessions' +quantity+ beside as many forked children.
      def waiting_overhead(count, quantity)
        overhead(count.to_s, "headline/h3-waiting-#{count}", "fork", quantity, against: "Forked child")
      end

      # The ids the readings place, so a row no reading shows can be found.
      def row_ids
        READINGS.flat_map(&:tables).flat_map { |table| table.rows.values.flat_map(&:values) }.map(&:row).uniq
      end
    end
  end
end

require_relative "sections/isolation"
require_relative "sections/overhead"
require_relative "sections/breakdown"
require_relative "sections/side_by_side"
require_relative "sections/system"
require_relative "sections/readings"
require_relative "sections/summary"
