# frozen_string_literal: true

require "test_helper"

# E2E — how #eval and #run end when the script exits: exit! ends the guest's
# process, while an exit the script raises is its own exception.
class TestE2ESandboxExit < Minitest::Test
  include E2eGuestHelper

  def sandbox = Kobako::Sandbox.new(wasm_path: REAL_WASM)

  # @behavior OC-055
  def test_a_guest_ending_its_own_process_fails_as_an_exit
    err = assert_raises(Kobako::ExitError, "Sandbox#eval of exit!(3) must raise Kobako::ExitError, not a trap") do
      sandbox.eval("$stderr.print 'bye'; exit!(3)")
    end

    assert_equal [3, true, "bye"], [err.status, err.execution.failed?, err.execution.stderr],
                 "the exit must carry status 3 and the failed run's Execution, its stderr kept"
    assert_match(/\ASandbox#eval failed: .*status 3/, err.message, "the message must name the verb and the status")
  end

  # @behavior OC-058
  def test_a_system_exit_escaping_the_script_is_its_own_exception
    err = assert_raises(Kobako::SandboxError, "Sandbox#eval of an unrescued exit(3) must raise Kobako::SandboxError") do
      sandbox.eval("exit(3)")
    end

    refute_kind_of Kobako::ExitError, err, "an exit the script raised is its exception, not the guest's process ending"
    assert_equal "SystemExit", err.class_name, "the failure must name SystemExit, the class the script raised"
  end
end
