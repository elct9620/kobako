# frozen_string_literal: true

require "test_helper"

# E2E — what an http endpoint's rules and a request policy let a script's
# Net::HTTP send, through the real Guest Binary against a peer the test holds.
class TestE2ENetworkHttpPolicy < Minitest::Test
  include E2eGuestHelper
  include NetworkPairs

  POLICED_REQUEST = <<~RUBY
    begin
      Net::HTTP.start("127.0.0.1", %<port>d) { |http| http.%<call>s }.code
    rescue Errno::EACCES
      :refused
    end
  RUBY

  def script(port, call) = format(POLICED_REQUEST, port:, call:)

  # Send `call` through a Sandbox built with network: +mock+, whose endpoint
  # the block builds.
  def answer(port, call, mock, &build)
    mock_sandbox(mock, &build).eval(script(port, call)).value
  end

  # The request a policy(:request) block is handed for a POST, and the code
  # the script reads back.
  def handed_post
    requests = []
    value = with_http_peer do |port, _, mock|
      answer(port, 'post("/items?x=1", "secret", { "X-Probe" => "yes" })', mock) do |net|
        net.endpoint("127.0.0.1", port:)
        net.policy(:request) { |request| (requests << request) && false }
      end
    end
    [value, requests.first]
  end

  # @behavior NW-046
  def test_an_endpoints_rules_admit_only_the_methods_and_paths_they_allow
    answers = %w[get("/repos/a/b") post("/repos/a/b","x")].map do |call|
      with_http_peer do |port, _, mock|
        answer(port, call, mock) { |net| net.endpoint("127.0.0.1", port:) { |e| e.allow :get, "/repos/**" } }
      end
    end

    assert_equal ["201", :refused], answers,
                 "Net::HTTP through an endpoint allowing GET /repos/** must send a GET there and refuse a POST"
  end

  BEARER = <<~RUBY
    Net::HTTP.new("127.0.0.1", %<port>d).get("/", { "Authorization" => "Bearer kobako-token" }).code
  RUBY

  # A Sandbox built with network: +mock+ reaching `port`, binding a bearer
  # credential the block answers.
  def bearer_sandbox(port, mock, &value)
    mock_sandbox(mock) do |net|
      net.endpoint("127.0.0.1", port:)
      net.credential(:bearer, placeholder: "kobako-token", &value)
    end
  end

  # @behavior NW-052
  def test_a_credential_is_never_set_on_a_request_in_clear
    call_count = 0
    with_http_peer do |port, requests, mock|
      bearer_sandbox(port, mock) { (call_count += 1) && "s3cret" }.eval(format(BEARER, port:))
      authorization = requests.pop.first.grep(/\Aauthorization:/i).first&.split(": ", 2)&.last

      assert_equal ["Bearer kobako-token", 0], [authorization, call_count],
                   "a credential must never be set on a request over http, nor asked for its value"
    end
  end

  BOUND_HTTPS = <<~RUBY
    begin
      Net::HTTP.start("api.test", 443, use_ssl: true) do |http|
        http.get("/", { "Authorization" => "Bearer kobako-token" })
      end
    rescue SystemCallError => e
      e.class.to_s
    end
  RUBY

  # What a bound HTTPS request to `api.test` raises when its credential's
  # block answers with +value+, and the addresses the Mock was asked to dial.
  def bound_request_with(&value)
    mock = mock_resolving({ "api.test" => "93.184.216.34" })
    error = mock_sandbox(mock) do |net|
      net.endpoint "api.test", port: 443
      net.credential(:bearer, placeholder: "kobako-token", &value)
    end.eval(BOUND_HTTPS).value
    [error, mock.dialed_addresses.size]
  end

  # @behavior NW-226
  def test_a_request_whose_credential_cannot_answer_is_refused_unsent
    answers = [bound_request_with { raise KeyError, "vault sealed" }, bound_request_with { nil }]

    assert_equal [["Errno::EACCES", 0], ["Errno::ECONNREFUSED", 1]], answers,
                 "a bound HTTPS request whose credential block raises a StandardError must raise Errno::EACCES " \
                 "with nothing dialed, and one whose block answers nil must still be dialed with no value"
  end

  # @behavior NW-047
  def test_a_request_policy_is_handed_the_request_and_refuses_it
    value, request = handed_post

    assert_equal [:refused, Kobako::Egress::Request, "POST", "http", "/items", "x=1"],
                 [value, request.class, request&.method, request&.scheme, request&.path, request&.query],
                 "a policy(:request) block must be handed a Kobako::Egress::Request with the method, scheme, " \
                 "path with no query, and the query, and its refusal must raise Errno::EACCES"
  end

  # @behavior NW-047
  def test_a_request_policy_is_handed_the_headers_and_the_finished_body
    request = handed_post.last

    assert_equal [%w[x-probe accept user-agent content-type], %w[x-probe yes], "secret", true],
                 [request&.headers&.map(&:first), request&.headers&.first, request&.body, request&.body&.frozen?],
                 "a policy(:request) block must be handed the headers as name and value pairs in the order sent, " \
                 "and a short body the script finished as a frozen String"
  end
end
