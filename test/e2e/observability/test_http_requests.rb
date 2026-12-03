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

  # A Service called, and its block reading the body, while the guest still
  # holds the response.
  HELD_GET = <<~RUBY
    Net::HTTP.new("127.0.0.1", %<port>d).request(Net::HTTP::Get.new("/greeting")) do |response|
      Host::Audit.call { response.read_body }
    end
    nil
  RUBY

  # The name of +span+'s parent, and what each of its events carries.
  def placement_of(events, span)
    entry, exit = events.select { |event| event.name == span }
    [events.find { |event| event.id == entry.parent_id }.name, exit.payload]
  end

  # @behavior OB-070
  def test_a_service_called_while_a_response_is_held_is_recorded_beside_the_request
    with_http_server do |port, _seen|
      sandbox = http_sandbox(port).bind("Host::Audit", ->(&block) { block.call.bytesize })
      events = sandbox.eval(format(HELD_GET, port: port)).events

      assert_equal ["sandbox:guest", {}], placement_of(events, "service:call"),
                   "a guest calling a Service inside Net::HTTP#request's block must record the service:call " \
                   "span under sandbox:guest, closed with no forced mark"
    end
  end

  def span(events)
    entry = events.find { |event| event.name == "net:http_request" && event.phase == :entry }
    [entry, events.find { |event| event.phase == :exit && event.id == entry&.id }]
  end

  # @behavior OB-039
  def test_an_http_request_is_recorded_with_its_url_and_its_status
    with_http_server do |port, _seen|
      entry, exit = span(http_sandbox(port).eval(format(GET, port: port)).events)

      assert_equal [{ method: "GET", url: "http://127.0.0.1:#{port}/greeting?lang=en" }, { status: 201 }],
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
