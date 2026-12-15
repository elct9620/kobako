# frozen_string_literal: true

# The subscribers the observability tests hand a sampled run, and the
# sandbox that hands them every run's record.
module SampledSubscribers
  # A subscriber that keeps every record handed to it.
  class KeepsRecords
    attr_reader :emits

    def initialize = @emits = []

    def emit(execution, error) = @emits << [execution, error]
  end

  # A subscriber that captures the name of the Thread a run starts on, and
  # keeps each context its records come back with.
  class CapturesThreadName
    attr_reader :contexts

    def initialize = @contexts = []

    def capture_context = Thread.current.name

    def emit(_execution, _error, context:) = @contexts << context
  end

  # A subscriber that raises on every record handed to it.
  class RaisesOnEmit
    def emit(*) = raise(ArgumentError, "subscriber failed")
  end

  def sandbox(*subscribers, **)
    Kobako::Sandbox.new(wasm_path: E2eGuestHelper::REAL_WASM, sample_rate: 1.0, subscribers:, **)
  end
end
