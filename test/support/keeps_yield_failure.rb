# frozen_string_literal: true

# Yields once and keeps whatever the yield raised.
class KeepsYieldFailure
  attr_reader :failure

  def each
    yield
  rescue Kobako::Error => e
    @failure = e
    nil
  end
end
