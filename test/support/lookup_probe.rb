# frozen_string_literal: true

# What a script's lookups answer, read through the real guest binary with no
# lookup made, for tests that compare each answer with CRuby's on Linux.
module LookupProbe
  # Each call's answer, an +Addrinfo+ shown as its inspect, or the class and
  # message it raises, and the getaddrinfo code a Socket::ResolutionError
  # carries.
  PROBE = <<~RUBY
    answer = lambda do |&call|
      shown = ->(value) { value.is_a?(Addrinfo) ? value.inspect : value }
      value = call.call
      value.is_a?(Array) ? value.map(&shown) : shown.call(value)
    rescue StandardError => e
      [e.class.to_s, e.respond_to?(:error_code) ? e.error_code : nil, e.message]
    end
  RUBY

  # The answer of each lambda source in +calls+, in order.
  def answers_of(calls)
    script = PROBE + "[#{calls.join(", ")}].map { |call| answer.call(&call) }"
    Kobako::Sandbox.new.eval(script).value
  end
end
