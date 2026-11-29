# frozen_string_literal: true

require "test_helper"

# E2E — an HTTP request a sampled run makes through the real Guest Binary,
# recorded as a net:http_request span from the URL the guest named to the
# status it read back, or to the failure that kept it from starting.
class TestObservabilityHttpRequests < Minitest::Test
  include E2eGuestHelper
  include NetworkLoopback
  include NetworkSandboxes

  GET = 'Net::HTTP.new("127.0.0.1", %<port>d).get("/greeting?lang=en").code'

  REFUSED_GET = <<~RUBY
    begin
      Net::HTTP.get("127.0.0.1", "/", %<port>d)
    rescue SystemCallError => e
      e.class.to_s
    end
  RUBY

  def span(events)
    entry = events.find { |event| event.name == "net:http_request" && event.phase == :entry }
    [entry, events.find { |event| event.phase == :exit && event.id == entry&.id }]
  end

  # @behavior OB-039
  def test_an_http_request_is_recorded_with_its_url_and_its_status
    with_http_server do |port, _seen|
      entry, exit = span(http_sandbox(port).eval(format(GET, port: port)).events)

      assert_equal [{ url: "http://127.0.0.1:#{port}/greeting?lang=en" }, { status: 201 }],
                   [entry&.payload, exit&.payload],
                   "a guest's Net::HTTP#get on a sampled Sandbox must record a net:http_request span from the " \
                   "URL it named to the status it read back"
    end
  end

  # @behavior OB-040
  def test_a_refused_http_request_closes_at_once_with_its_failure
    _, exit = span(http_sandbox(1).eval(format(REFUSED_GET, port: 2)).events)

    assert_equal %w[HttpError Denied], exit&.payload&.fetch(:exception, nil),
                 "a guest's Net::HTTP to an authority no entry names must close its net:http_request span " \
                 "with the refusal as its exception"
  end
end
