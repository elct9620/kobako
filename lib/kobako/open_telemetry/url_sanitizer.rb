# frozen_string_literal: true

require "uri"

module Kobako
  module OpenTelemetry
    # Keeps back what +url.full+ must not carry, as the semantic conventions
    # sanitize a URL: its credentials, and the values of its sensitive query
    # parameters. A list a host app gives replaces the conventions' whole, as
    # their +sensitive_query_parameters+ setting does.
    class UrlSanitizer # :nodoc:
      # The query keys whose values the conventions keep back.
      SENSITIVE_QUERY_PARAMETERS = %w[X-Amz-Signature X-Amz-Credential X-Amz-Security-Token AWSAccessKeyId
                                      Signature sig X-Goog-Signature].freeze

      REDACTED = "REDACTED"

      def initialize(sensitive_query_parameters = nil)
        @sensitive_query_parameters = (sensitive_query_parameters || SENSITIVE_QUERY_PARAMETERS).map(&:to_s).freeze
      end

      def sanitize(uri)
        uri.userinfo = "#{REDACTED}:#{REDACTED}" if uri.userinfo
        uri.query = uri.query&.split("&")&.map { |pair| redact_pair(pair) }&.join("&")
        uri
      end

      private

      # A key is read as the server reads it, so one written in percent
      # escapes is kept back too.
      def redact_pair(pair)
        key, = pair.split("=", 2)
        @sensitive_query_parameters.include?(URI.decode_www_form_component(key.to_s)) ? "#{key}=#{REDACTED}" : pair
      rescue ArgumentError
        pair
      end
    end
  end
end
