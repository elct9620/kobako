# frozen_string_literal: true

# The accesses the egress rules refuse a guest, as the observability journeys
# under test/e2e/ read them back: what the guest read, and what the trace says.
module DeniedAccess
  PRIVATE = "10.0.0.7"
  OTHER_PRIVATE = "10.0.0.8"
  PUBLIC = "93.184.216.34"

  RESCUE_SCRIPT = <<~RUBY
    begin
      %s
      :reached
    rescue StandardError => e
      e.class.to_s
    end
  RUBY

  # What the guest read as it ran +script+ in +sandbox+, and the name and
  # payload of each instant the run recorded.
  def denials(sandbox, script)
    execution = sandbox.eval(format(RESCUE_SCRIPT, script))
    instants = execution.events.select { |event| event.phase == :instant }
    [execution.value, instants.map { |event| [event.name, event.payload] }]
  end
end
