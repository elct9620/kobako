# frozen_string_literal: true

require_relative "sections"
require_relative "table_view"

module Kobako
  module Bench
    # The README's parts after its method. Each part opens with what it
    # shows; each of its sub-sections describes what runs, shows its
    # tables, then explains how to read them. A part or a sub-section is
    # left out when the result holds none of its rows.
    module Body
      ISOLATION = "kobako and two types of process isolation run the same work. Lower is better."
      BREAKDOWN = "These tables show where the time of a step goes, and how much the step time changes."
      SCALING = "These tables show how time and memory increase with more runs, larger payloads, and more instances. " \
                "Other setups have no equivalent values, so the tables compare them with the previous release."
      VM = "The mruby VM of the guest and CRuby run the same script. The last column is kobako divided by CRuby."

      module_function

      # The parts for +rows+; +previous+ tells whether a previous release ran.
      def parts(rows, previous)
        [part("Isolation Comparison", ISOLATION, Sections::ISOLATION, rows),
         part("Cost Breakdown", BREAKDOWN, [Sections::BREAKDOWN, Sections::DISTRIBUTION], rows),
         part("Scaling", SCALING, Sections::SCALING, rows, previous: previous),
         part("mruby VM vs. CRuby", VM, Sections::VM, rows)].compact
      end

      # A part headed +heading+, its +text+ then its sub-sections, or +nil+
      # when none of them has a table. Only a part whose values have no
      # counterpart sets them beside the +previous+ release.
      def part(heading, text, sections, rows, previous: false)
        subsections = sections.filter_map { |section| subsection(section, rows, previous: previous) }
        ["## #{heading}", text, *subsections].join("\n\n") unless subsections.empty?
      end

      # A sub-section: what runs, its table, then its notes on how to read
      # it, each note a sentence of one paragraph; +nil+ with no table. A
      # section without a heading sits under the one before it.
      def subsection(section, rows, previous: false)
        table = table(section, rows, previous)
        return unless table

        [("### #{section.heading}" if section.heading), section.text, table,
         (section.notes.join(" ") unless section.notes.empty?)].compact.join("\n\n")
      end

      def table(section, rows, previous)
        case section
        when Sections::Matrix then TableView.matrix(section, rows, previous: previous)
        when Sections::Comparison then TableView.overhead(section, rows)
        end
      end
    end
  end
end
