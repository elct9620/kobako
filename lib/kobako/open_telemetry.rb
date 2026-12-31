# frozen_string_literal: true

module Kobako
  # The subscriber kobako ships for OpenTelemetry. The +opentelemetry-api+
  # gem loads only once a Subscriber is built.
  module OpenTelemetry
  end
end

require_relative "open_telemetry/url_sanitizer"
require_relative "open_telemetry/conventions"
require_relative "open_telemetry/content"
require_relative "open_telemetry/compression"
require_relative "open_telemetry/translator"
require_relative "open_telemetry/subscriber"
