# frozen_string_literal: true

require "test_helper"

# A Guest Binary that imports no +preamble+ never learns what the host app
# set, so the host answers for what the guest would drop in silence.
class TestUnreadPreamble < Minitest::Test
  include GuestGuard

  # Its downcall writes `hi` and answers nil, and it asks for no Preamble.
  GUEST_PATH = TestPaths.fixture("minimal_command.wat")

  def setup
    require_fixture(GUEST_PATH)
  end

  # @behavior RT-458
  def test_a_guest_that_never_asks_for_its_preamble_is_refused_a_critical_flag
    refusal = assert_raises(Kobako::UnsupportedFlagError) { sandbox_with_flag(advisory: false).eval("") }
    execution = sandbox_with_flag(advisory: true).eval("")

    assert_equal ["", nil, "hi"], [refusal.execution.stdout, execution.value, execution.stdout],
                 "Sandbox#eval over a Guest Binary importing no preamble must fail with UnsupportedFlagError " \
                 "before the guest writes anything under a critical flag, and run it under an advisory one"
  end

  private

  def sandbox_with_flag(advisory:)
    Kobako::Sandbox.new(wasm_path: GUEST_PATH).flag(:no_such_flag, advisory:)
  end
end
