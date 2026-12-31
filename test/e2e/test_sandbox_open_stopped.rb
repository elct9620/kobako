# frozen_string_literal: true

require "test_helper"

# E2E — a process the host app stops before its waiter ran at all, through
# the real guest binary.
class TestE2ESandboxOpenStopped < Minitest::Test
  include E2eGuestHelper

  STOPS = {
    "Thread#kill" => lambda(&:kill),
    "Thread#raise" => ->(waiter) { waiter.raise(Interrupt, "stop") }
  }.freeze

  # The waiter waits for the GVL this Thread keeps, so the stop reaches it
  # before it runs, or as it runs where the scheduler steps in between.
  # @behavior PS-039
  def test_a_process_stopped_before_it_starts_still_ends_its_piped_outputs
    results = STOPS.transform_values { |stop| ends_after?(&stop) }

    assert_equal STOPS.transform_values { [true, true] }, results,
                 "Sandbox#open's piped stdout and stderr must each read their end once the waiter is stopped " \
                 "right after #open returns"
  end

  private

  # Whether each piped output of a process that prints nothing reads its end
  # once the waiter is stopped at once.
  def ends_after?
    stdin, stdout, stderr, waiter = Kobako::Sandbox.new(wasm_path: REAL_WASM).open("-e", "nil")
    waiter.report_on_exception = false
    yield waiter
    [stdout, stderr].map { |output| !output.wait_readable(Handshake::MAX_WAIT).nil? && output.eof? }
  ensure
    [stdin, stdout, stderr].each { |io| io&.close }
  end
end
