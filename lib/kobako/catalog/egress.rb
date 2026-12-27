# frozen_string_literal: true

module Kobako
  module Catalog
    class Egress < Data.define(:name, :entry) # :nodoc:
      # The entry named +name+: +entry+ as it stands, or a Builder adding what
      # the block declares to it. Raises TypeError for a name of another class,
      # and ArgumentError for an empty name, which no Context could replace it
      # by.
      def initialize(name:, entry:)
        name = Catalog.to_utf8(Kobako.to_name(name, "egress name"), "egress name").freeze
        Kobako::Egress.validate_name(name)

        if block_given?
          entry = Kobako::Egress::Builder.new(entry)
          yield entry
        end
        super
      end

      # The kind and name a Context replaces this entry by, so a Grant of
      # another kind never meets it.
      def key = [:egress, name]

      # Why +other+ cannot be given beside this entry, or +nil+: a name means
      # one entry, as a path means one Mount.
      def conflict(other)
        "egress entry #{name.inspect} is already given" if other.key == key
      end

      # The entry as the native side reads it.
      def to_native = [name, entry]
    end
  end
end
