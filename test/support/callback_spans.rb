# frozen_string_literal: true

# The spans a sampled run records, its calls into the host app's Ruby among
# them, as the observability journeys under test/e2e/ read them back.
module CallbackSpans
  RESCUING_SCRIPT = <<~RUBY
    begin
      %<script>s
    rescue SystemCallError => e
      e.class.to_s
    end
  RUBY

  # A guest's HTTPS request to api.test bound to a `kobako-token` credential.
  BOUND_HTTPS = <<~RUBY
    Net::HTTP.start("api.test", 443, use_ssl: true) do |http|
      http.get("/", { "Authorization" => "Bearer kobako-token" })
    end
  RUBY

  # The entry of the first +name+ span whose payload holds each of +asked+,
  # and the exit that closes it.
  def span(events, name, **asked)
    entry = events.find { |event| event.name == name && event.phase == :entry && asked <= event.payload }
    [entry, events.find { |event| event.phase == :exit && event.id == entry&.id }]
  end

  # The payload of the exit closing the first +name+ span. A span that never
  # opened or never closed fails the test, saying which.
  def exit_payload_of(events, name)
    entry, exit = span(events, name)
    flunk("the run recorded no #{name} entry: that part never started") unless entry
    flunk("the #{name} span never closed: the run ended inside it") unless exit
    exit.payload
  end

  # Evaluate +script+ in +sandbox+, answering the class of the SystemCallError
  # it raised, with the entry and exit of the +name+ span #span finds.
  def eval_rescuing(sandbox, script, name, **asked)
    execution = sandbox.eval(format(RESCUING_SCRIPT, script: script))
    [execution.value, *span(execution.events, name, **asked)]
  end
end
