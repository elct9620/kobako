# frozen_string_literal: true

require "uri"

module Kobako
  module OpenTelemetry
    # How each of kobako's spans reads in OpenTelemetry's semantic
    # conventions. A span the conventions name stably takes their words:
    #
    #   net:http_request   an HTTP client span, named by its method
    #   net:connect        network.peer.address and network.peer.port
    #
    # Every other span keeps kobako's words under the "kobako." prefix, and a
    # guest span keeps the guest's own.
    module Conventions # :nodoc:
      GUEST_SPAN = "guest:instrument"
      HTTP_REQUEST = "net:http_request"
      CONNECT = "net:connect"

      # The methods the conventions know; another is recorded as +_OTHER+.
      KNOWN_METHODS = %w[CONNECT DELETE GET HEAD OPTIONS PATCH POST PUT QUERY TRACE].freeze

      # The query keys whose values the conventions keep out of +url.full+.
      SIGNATURE_KEYS = %w[X-Amz-Signature X-Amz-Credential X-Amz-Security-Token AWSAccessKeyId Signature sig
                          X-Goog-Signature].freeze

      REDACTED = "REDACTED"

      module_function

      def name(event)
        case event.name
        when GUEST_SPAN then event.payload[:label]
        when HTTP_REQUEST then known_method(event.payload[:method]) || "HTTP"
        else event.name
        end
      end

      def kind(event) = event.name == HTTP_REQUEST ? :client : :internal

      # What a span carries from its entry, given as the span starts so a
      # sampler reads it.
      def entry_attributes(event)
        case event.name
        when GUEST_SPAN then {}
        when HTTP_REQUEST then request(event.payload[:method], event.payload[:url])
        when CONNECT then peer(event.payload[:address])
        else prefixed(event.payload)
        end
      end

      # What a span carries from its exit, its exception apart.
      def exit_attributes(event)
        payload = event.payload.except(:exception).compact
        case event.name
        when GUEST_SPAN then payload.to_h { |key, value| [key == :forced ? "kobako.forced" : key.to_s, value] }
        when HTTP_REQUEST then prefixed(payload.except(:status)).merge(response(payload[:status]))
        else prefixed(payload)
        end
      end

      # The status an HTTP client span failed with, as its +error.type+.
      def error_status(event)
        status = event.payload[:status]
        status.to_s if event.name == HTTP_REQUEST && status.is_a?(Integer) && status >= 400
      end

      def prefixed(payload) = payload.compact.transform_keys { |key| "kobako.#{key}" }

      def known_method(method) = (method if KNOWN_METHODS.include?(method))

      def request(method, url)
        known = known_method(method)
        attributes = { "http.request.method" => known || "_OTHER" }
        attributes["http.request.method_original"] = method unless known
        attributes.merge(target(url))
      end

      # Where a request went. A URL that cannot be read is left out whole,
      # since nothing then tells what in it to keep back.
      def target(url)
        uri = URI.parse(url)
        { "server.address" => uri.hostname, "server.port" => uri.port, "url.full" => redacted(uri).to_s }
      rescue URI::InvalidURIError
        {}
      end

      def redacted(uri)
        uri.userinfo = "#{REDACTED}:#{REDACTED}" if uri.userinfo
        uri.query = uri.query&.split("&")&.map { |pair| redacted_pair(pair) }&.join("&")
        uri
      end

      def redacted_pair(pair)
        key, = pair.split("=", 2)
        SIGNATURE_KEYS.include?(key) ? "#{key}=#{REDACTED}" : pair
      end

      def response(status) = status ? { "http.response.status_code" => status } : {}

      def peer(address)
        host, _, port = address.rpartition(":")
        { "network.peer.address" => host.delete_prefix("[").delete_suffix("]"), "network.peer.port" => port.to_i }
      end
    end
  end
end
