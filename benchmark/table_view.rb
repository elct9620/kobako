# frozen_string_literal: true

require_relative "cells"
require_relative "sections"

module Kobako
  module Bench
    # The tables of the pages as Markdown over a result's rows, keyed by
    # id. Each answers +nil+ when the result holds none of its rows.
    module TableView
      # One column a Matrix shows: the +column+ it reads, under +header+,
      # as its values or, +against+ the previous release, as their ratio.
      Shown = Data.define(:header, :column, :quantity, :against)

      # What a cell holds when nothing was measured for it.
      EMPTY = ["n/a", "—"].freeze

      module_function

      def table(header, lines)
        [line(header), "|#{"---|" * header.size}", *lines.map { |cells| line(cells) }].join("\n")
      end

      def line(cells) = "| #{cells.join(" | ")} |"

      # The Cells of +id+'s +quantity+, or +nil+ when the result holds no such row.
      def cells(rows, id, quantity) = (Cells.new(id, rows[id], quantity) if rows.key?(id))

      # A Sections::Matrix: a line per row, a cell per column, and "n/a"
      # where the row has no such cell. With +previous+, each column of
      # kobako's own values is followed by their ratio to the previous
      # release's, as benchstat follows a column with its "vs base".
      def matrix(matrix, rows, previous: false)
        shown = shown(matrix, previous)
        lines = matrix.rows.map do |label, cells|
          [label, *shown.map { |column| matrix_cell(cells[column.column], rows, column) }]
        end
        return if lines.flat_map { |cells| cells.drop(1) }.all? { |cell| EMPTY.include?(cell) }

        table([matrix.corner, *shown.map(&:header)], lines)
      end

      def shown(matrix, previous)
        matrix.columns.flat_map do |column, quantity|
          values = Shown.new(header: column, column: column, quantity: quantity, against: false)
          compared = previous && own?(matrix, column)
          [values, *(values.with(header: "vs. previous", against: true) if compared)]
        end
      end

      # True when every cell of +column+ is kobako's own value.
      def own?(matrix, column)
        matrix.rows.values.filter_map { |cells| cells[column] }.all? { |cell| cell.source.nil? }
      end

      def matrix_cell(cell, rows, column)
        return "n/a" if cell.nil?

        found = cells(rows, cell.row, cell.quantity || column.quantity)
        return "—" unless found
        return found.against_previous if column.against

        cell.source ? found.show(found.value(cell.source)) : found.measured
      end

      # A Sections::Glance: a line per measure whose figures the result
      # holds, "n/a" where a setup has no such measure, then its notes.
      def summary(glance, rows)
        lines = glance.lines.filter_map do |label, figures|
          cells = figures.map { |figure| figure ? quote(figure, rows) : "n/a" }
          [label, *cells] unless cells.include?(nil)
        end
        parts = [(table([glance.corner, *glance.columns], lines) unless lines.empty?),
                 sentences(glance.notes, rows)].compact
        parts.join("\n\n") unless parts.empty?
      end

      # The Sections::Sentences whose figures the result holds, a line each.
      def sentences(sentences, rows)
        lines = sentences.filter_map do |sentence|
          values = sentence.figures.transform_values { |figure| quote(figure, rows) }
          format(sentence.text, values) unless values.value?(nil)
        end
        lines.join("\n") unless lines.empty?
      end

      # A Sections::Figure or Sections::Ratio as the sentence quotes it, or
      # +nil+ when the result does not hold it.
      def quote(figure, rows)
        return ratio(figure, rows) if figure.is_a?(Sections::Ratio)

        found = cells(rows, figure.row, figure.quantity)
        value = found&.value(figure.source)
        return if value.nil?

        figure.source ? found.show(value) : found.rounded
      end

      def ratio(ratio, rows)
        over, under = [ratio.over, ratio.under].map do |figure|
          cells(rows, figure.row, figure.quantity)&.value(figure.source)
        end
        Units.ratio(over, under) unless over.nil? || under.nil?
      end

      # A Sections::Comparison: a line per entry, kobako with its spread,
      # the other setup, and kobako over that setup.
      def overhead(comparison, rows)
        found = comparison.entries.filter_map do |entry|
          (cells = cells(rows, entry.row, entry.quantity)) && [entry, cells]
        end
        return if found.empty?

        against = found.first.first.against
        table([comparison.corner, "kobako", against, "kobako ÷ #{against}"],
              found.map { |entry, cells| overhead_line(entry, cells) })
      end

      def overhead_line(entry, cells)
        other = cells.value(entry.reference)
        [entry.workload, cells.measured, cells.show(other), Units.ratio(cells.value, other)]
      end
    end
  end
end
