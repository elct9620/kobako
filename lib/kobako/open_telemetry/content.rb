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
        when Hash then value.to_h { |key, item| [jsonable(key).to_s, jsonable(item)] }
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
