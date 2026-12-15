# frozen_string_literal: true

require "uri"

module Kobako
  module OpenTelemetry
    # How each of kobako's spans reads in OpenTelemetry's semantic
    # conventions. A name they hold at release candidate or stable is theirs:
    #
    #   service:call       an RPC client span, named by its Service/method
    #   net:http_request   an HTTP client span, named by its method
    #   net:connect        network.peer.address and network.peer.port of
    #                      the real address it dialed
    #   sandbox:invocation process.exit.code of a Sandbox#open, failing on
    #                      one other than 0, as a command's span does
    #
    # Every other span keeps kobako's words under the "kobako." prefix, and a
    # guest span keeps the guest's own.
    module Conventions # :nodoc:
      GUEST_SPAN = "guest:instrument"
      SERVICE_CALL_SPAN = "service:call"
      HTTP_REQUEST_SPAN = "net:http_request"
      CONNECT_SPAN = "net:connect"
      ROOT_SPAN = "sandbox:invocation"

      # The keys kobako adds to a guest's exit, which the guest cannot write.
      KOBAKO_EXIT_KEYS = %i[forced dropped_fields].freeze

      # The methods the conventions know; another is recorded as +_OTHER+.
      KNOWN_METHODS = %w[CONNECT DELETE GET HEAD OPTIONS PATCH POST PUT QUERY TRACE].freeze

      # The variable the conventions name for a comma-separated list of
      # methods that replaces KNOWN_METHODS whole; empty, it is unset.
      KNOWN_METHODS_VARIABLE = "OTEL_INSTRUMENTATION_HTTP_KNOWN_METHODS"

      # The query keys whose values stay out of +url.full+, as the
      # conventions name them.
      SIGNATURE_KEYS = %w[X-Amz-Signature X-Amz-Credential X-Amz-Security-Token AWSAccessKeyId Signature sig
                          X-Goog-Signature].freeze

      REDACTED = "REDACTED"

      # The +rpc.system.name+ of a Service call, kobako's own wire.
      RPC_SYSTEM = "kobako"

      # The method of a call or a request the conventions cannot name.
      OTHER_METHOD = "_OTHER"

      module_function

      def name_of(event)
        case event.name
        when GUEST_SPAN then event.payload[:label]
        when SERVICE_CALL_SPAN then rpc_method_of(event.payload) || RPC_SYSTEM
        when HTTP_REQUEST_SPAN then canonical_method_of(event.payload[:method]) || "HTTP"
        else event.name
        end
      end

      def kind_of(event) = [SERVICE_CALL_SPAN, HTTP_REQUEST_SPAN].include?(event.name) ? :client : :internal

      # What a span carries from its entry, given as the span starts so a
      # sampler reads it.
      def entry_attributes_of(event)
        case event.name
        when GUEST_SPAN then {}
        when SERVICE_CALL_SPAN then call_attributes_of(event.payload)
        when HTTP_REQUEST_SPAN then request_attributes_of(event.payload[:method], event.payload[:url])
        else prefix(event.payload)
        end
      end

      # What a span carries from its exit, its exception apart.
      def exit_attributes_of(event)
        payload = event.payload.except(:exception)
        case event.name
        when GUEST_SPAN then guest_attributes_of(payload)
        when HTTP_REQUEST_SPAN then prefix(payload.except(:status)).merge(response_attributes_of(payload[:status]))
        when CONNECT_SPAN then prefix(payload.except(:real_address)).merge(peer_attributes_of(payload[:real_address]))
        else prefix(payload)
        end
      end

      # The status a span failed with, as its +error.type+: an HTTP client
      # span's from 400 up, or a process's exit status other than 0.
      def error_status_of(event, execution)
        case event.name
        when HTTP_REQUEST_SPAN
          status = event.payload[:status]
          status.to_s if status.is_a?(Integer) && status >= 400
        when ROOT_SPAN
          code = exit_code_of(execution)
          code.to_s if code&.nonzero?
        end
      end

      # A process's exit status, which its Execution holds as its value.
      def exit_code_of(execution) = (execution.value if execution.verb == :open)

      def prefix(payload) = payload.compact.transform_keys { |key| "kobako.#{key}" }

      # A guest's keys stay its own, all but the ones kobako adds. An empty
      # key names no attribute OpenTelemetry allows, and its Ruby SDK takes no
      # +nil+ value, so such a field is left out and counted with the ones the
      # guest left out.
      def guest_attributes_of(payload)
        fields = payload.reject { |key, value| key.empty? || value.nil? }
        dropped_fields = payload.size - fields.size
        fields[:dropped_fields] = fields.fetch(:dropped_fields, 0) + dropped_fields if dropped_fields.positive?
        fields.to_h { |key, value| [KOBAKO_EXIT_KEYS.include?(key) ? "kobako.#{key}" : key.to_s, value] }
      end

      # A call names its Service by the path the guest called it through; a
      # Handle's integer id names no Service.
      def rpc_method_of(payload) = ("#{payload[:target]}/#{payload[:method]}" if payload[:target].is_a?(String))

      def call_attributes_of(payload)
        rpc_method = rpc_method_of(payload)
        attributes = { "rpc.system.name" => RPC_SYSTEM, "rpc.method" => rpc_method || OTHER_METHOD }
        attributes["rpc.method_original"] = payload[:method] unless rpc_method
        attributes
      end

      def canonical_method_of(method) = (method if known_methods.include?(method))

      def known_methods
        names = ENV.fetch(KNOWN_METHODS_VARIABLE, "").split(",").map(&:strip).reject(&:empty?)
        names.empty? ? KNOWN_METHODS : names
      end

      def request_attributes_of(method, url)
        canonical = canonical_method_of(method)
        attributes = { "http.request.method" => canonical || OTHER_METHOD }
        attributes["http.request.method_original"] = method unless canonical
        attributes.merge(target_attributes_of(url))
      end

      # Where a request went. A URL that cannot be read is left out whole,
      # since nothing then tells what in it to keep back.
      def target_attributes_of(url)
        uri = URI.parse(url)
        { "server.address" => uri.hostname, "server.port" => uri.port, "url.full" => redact(uri).to_s }
      rescue URI::InvalidURIError
        {}
      end

      def redact(uri)
        uri.userinfo = "#{REDACTED}:#{REDACTED}" if uri.userinfo
        uri.query = uri.query&.split("&")&.map { |pair| redact_pair(pair) }&.join("&")
        uri
      end

      # A key is read as the server reads it, so one written in percent
      # escapes is kept back too.
      def redact_pair(pair)
        key, = pair.split("=", 2)
        SIGNATURE_KEYS.include?(URI.decode_www_form_component(key.to_s)) ? "#{key}=#{REDACTED}" : pair
      rescue ArgumentError
        pair
      end

      def response_attributes_of(status) = status ? { "http.response.status_code" => status } : {}

      def peer_attributes_of(address)
        return {} unless address

        host, _, port = address.rpartition(":")
        { "network.peer.address" => host.delete_prefix("[").delete_suffix("]"), "network.peer.port" => port.to_i }
      end
    end
  end
end
