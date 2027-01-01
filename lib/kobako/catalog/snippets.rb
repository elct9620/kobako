# frozen_string_literal: true

require_relative "../snippet"

module Kobako
  module Catalog
    class Snippets # :nodoc:
      def initialize
        @entries = [] # : Array[Kobako::Snippet::Source | Kobako::Snippet::Bytecode]
        @bytecodes = {} # : Hash[Kobako::Snippet::Source, String]
        @compile_tried = false
        # Keyed by the bytecode table itself, as hashing its bytecode would
        # cost each invocation what sealing saves it.
        @sealed_preambles = {} # : Hash[Hash[Kobako::Snippet::Source, String], Kobako::Runtime::SealedPreamble]
        @sealed_preambles.compare_by_identity
      end

      # Projected here so the entry value objects stay pure carriers.
      def entries
        entries_with(@bytecodes)
      end

      # The Preamble the block seals from the #entries an invocation sends
      # now, sealed once for each table: the source before a compile
      # answers, its bytecode after.
      def sealed_preamble
        bytecodes = @bytecodes
        @sealed_preambles[bytecodes] ||= yield(entries_with(bytecodes))
      end

      # Has the block compile the source snippets, once, so every invocation
      # after replays their bytecode instead of compiling them again. The
      # block takes the #entries and answers one bytecode per source, or
      # +nil+; when nothing comes back the source keeps replaying, and the
      # attempt is not repeated.
      def compile
        return if @compile_tried

        @compile_tried = true
        sources = @entries.grep(Snippet::Source)
        return if sources.empty?

        bytecodes = yield(entries) or return
        @bytecodes = sources.zip(bytecodes).to_h.compact
        nil
      end

      # Bytecode stays unchecked on the host; the guest validates it at
      # first replay.
      def register(code: nil, name: nil, binary: nil)
        if binary
          raise ArgumentError, "cannot combine binary: with code: / name:" if code || name

          register_binary(binary)
        else
          add(source(code, name))
        end
      end

      # The source snippet #add can take, refused here when its text, its
      # name, or a name already taken rules it out.
      def source(code, name)
        code, name = ensure_source_args(code, name)
        body = Catalog.to_utf8(code, "code")

        name_sym = Kobako.to_constant_name(name, "snippet name")
        if @entries.any? { |e| e.is_a?(Snippet::Source) && e.name == name_sym }
          raise ArgumentError, "snippet #{name_sym.inspect} already preloaded"
        end

        Snippet::Source.new(name: name_sym, body:)
      end

      def add(snippet)
        @entries << snippet
        nil
      end

      private

      # The +code:+ type check runs first so an explicit +code: nil+ reads
      # as a type error rather than a missing keyword.
      def ensure_source_args(code, name)
        raise ArgumentError, "missing keyword: code: + name:, or binary:" if code.nil? && name.nil?
        raise TypeError, "code must be a String, got #{code.class}" unless code.is_a?(String)
        raise ArgumentError, "missing keyword: name:" if name.nil?

        [code, name]
      end

      # Kept as bytes whatever encoding the caller tagged them with, since
      # the guest reads them as bytecode rather than text.
      def register_binary(bytes)
        raise TypeError, "binary must be a String, got #{bytes.class}" unless bytes.is_a?(String)

        add(Snippet::Bytecode.new(body: bytes.dup.force_encoding(Encoding::ASCII_8BIT)))
      end

      def entries_with(bytecodes)
        @entries.map { |entry| entry_tuple(entry, bytecodes) }
      end

      # A bytecode entry carries no name: its canonical name lives in the
      # bytecode's +debug_info+ and is read by the guest at load time.
      def entry_tuple(entry, bytecodes)
        case entry
        when Snippet::Source
          bytecode = bytecodes[entry]
          bytecode ? [Snippet::Bytecode::KIND, nil, bytecode] : [Snippet::Source::KIND, entry.name.to_s, entry.body]
        else
          [Snippet::Bytecode::KIND, nil, entry.body]
        end
      end
    end
  end
end
