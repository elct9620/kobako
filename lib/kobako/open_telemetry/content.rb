# frozen_string_literal: true

require "json"

module Kobako
  module OpenTelemetry
    # What a run recording content shows a trace viewer, under the names
    # OpenInference gives a span's input and output, which Langfuse and
    # Phoenix read off any span:
    #
    #   arguments, result   input.value, output.value: the decoded value as
    #                       JSON, of mime type application/json
    #   source              input.value, of text/plain
    #   argv                input.value, the list as JSON
    #   stdout, stderr      kobako.stdout, kobako.stderr; stdout is also the
    #                       output.value of a run that answers no value
    #
    # Only kobako's own spans carry content; a guest span's keys stay the
    # guest's, whatever they are named.
    module Content # :nodoc:
      SPANS = %w[sandbox:invocation service:call service:yield].freeze
      ENTRY_KEYS = %i[arguments source argv].freeze
      EXIT_KEYS = %i[result stdout stderr].freeze
      JSON_TYPE = "application/json"
      TEXT_TYPE = "text/plain"

      module_function

      # +event+ without its content, and the content apart, read by +keys+.
      def split(event, keys)
        return [event, {}] unless SPANS.include?(event.name)

        [event.with(payload: event.payload.except(*keys)), event.payload.slice(*keys)]
      end

      def input_of(content)
        if content.key?(:source) then value_of("input", content[:source], TEXT_TYPE)
        elsif content.key?(:argv) then value_of("input", JSON.generate(content[:argv]), JSON_TYPE)
        elsif content.key?(:arguments) then wire_of("input", content[:arguments])
        else {}
        end
      end

      def output_of(content)
        text = { "kobako.stdout" => content[:stdout], "kobako.stderr" => content[:stderr] }.compact
        if content.key?(:result) then text.merge(wire_of("output", content[:result]))
        elsif content.key?(:stdout) then text.merge(value_of("output", content[:stdout], TEXT_TYPE))
        else text
        end
      end

      def value_of(direction, value, type) = { "#{direction}.value" => value, "#{direction}.mime_type" => type }

      # The wire's bytes as JSON. They are the guest's to write, so bytes
      # that do not decode leave the value out rather than fail the export.
      # The codec already bounds how deep a value nests, so JSON keeps no
      # bound of its own below it.
      def wire_of(direction, bytes)
        value = jsonable(Codec::Decoder.decode(bytes))
        value_of(direction, JSON.generate(value, max_nesting: false), JSON_TYPE)
      rescue Codec::Error
        {}
      end

      # +value+ as JSON holds it: text kept as UTF-8, each value it cannot
      # hold, as NaN or a Handle, by its inspection.
      def jsonable(value)
        case value
        when Array then value.map { |item| jsonable(item) }
        when Hash then members_of(value)
        else scalar_of(value)
        end
      end

      # The JSON members of +hash+, each named by its key's text, or by its
      # inspection where another key of the same text, as a Symbol beside a
      # String, took that one. Where the inspection is taken too, as by a
      # third NaN, the last value stays, as a JSON object keeps it.
      def members_of(hash)
        named = {} # : Hash[String, untyped]
        hash.each_with_object(named) do |(key, item), members|
          name = key_of(key)
          name = legible(key).inspect if members.key?(name)
          members[name] = jsonable(item)
        end
      end

      # +key+ as the text JSON names a member by. A container is inspected
      # whole and once, since a text quoted within another doubles its escapes
      # at every level the guest nests.
      def key_of(key)
        case key
        when Array, Hash then legible(key).inspect
        else scalar_of(key).to_s
        end
      end

      # +value+ with each text in it kept as UTF-8, its keys still values. Its
      # Hashes compare keys by identity, as nothing looks one up.
      def legible(value)
        case value
        when Array then value.map { |item| legible(item) }
        when Hash
          pairs = {} # : Hash[untyped, untyped]
          value.each_with_object(pairs.compare_by_identity) { |(key, item), kept| kept[legible(key)] = legible(item) }
        else scalar_of(value)
        end
      end

      def scalar_of(value)
        case value
        when String then value.dup.force_encoding(Encoding::UTF_8).scrub
        when Float then value.finite? ? value : value.inspect
        when Symbol, Integer, true, false, nil then value
        else value.inspect
        end
      end
    end
  end
end
