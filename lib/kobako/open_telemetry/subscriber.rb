# frozen_string_literal: true

module Kobako
  module OpenTelemetry
    # A subscriber that turns each sampled run's trace into OpenTelemetry
    # spans on a tracer provider:
    #
    #   Kobako.subscribe(Kobako::OpenTelemetry::Subscriber.new)
    #
    # The root span is a child of whatever span is current where the run
    # started, so a run inside a request's span joins that request's trace.
    # An HTTP request's span is named by its method when the method is known,
    # and +OTEL_INSTRUMENTATION_HTTP_KNOWN_METHODS+, a comma-separated list,
    # replaces the methods the conventions know.
    class Subscriber
      # A subscriber on +tracer_provider+, or on the global
      # <tt>OpenTelemetry.tracer_provider</tt> when none is given. A
      # request's +url.full+ keeps back the values of
      # +sensitive_query_parameters+, a list of query keys that replaces the
      # conventions' own whole. Raises LoadError when the +opentelemetry-api+
      # gem cannot be loaded.
      def initialize(tracer_provider: nil, sensitive_query_parameters: nil)
        begin
          require "opentelemetry"
        rescue LoadError
          raise LoadError, "Kobako::OpenTelemetry::Subscriber needs the opentelemetry-api gem; add it to the Gemfile"
        end
        provider = tracer_provider || ::OpenTelemetry.tracer_provider
        @tracer = provider.tracer("kobako", Kobako::VERSION)
        @guest_tracer = provider.tracer("kobako.guest", Kobako::VERSION)
        @url_sanitizer = UrlSanitizer.new(sensitive_query_parameters)
      end

      # The context current where a run starts, which kobako hands back to
      # #emit wherever the run ends, as a Sandbox#open does on a Thread of its
      # own.
      def capture_context = ::OpenTelemetry::Context.current

      # Turn +execution+'s trace into spans, its root under +context+, or
      # under the current one when none is given. +error+ adds nothing, since
      # the root exit already carries what ended the run.
      def emit(execution, _error, context: nil)
        context ||= ::OpenTelemetry::Context.current
        Translator.new(@tracer, @guest_tracer, execution, context, @url_sanitizer).translate
      end
    end
  end
end
