# frozen_string_literal: true

require "test_helper"
require "support/process_conversation"

# E2E — Sandbox#open runs a command, a Guest Binary that exports a program's
# own entry and serves no script.
class TestE2ECommand < Minitest::Test
  include ProcessConversation

  COMMAND_PATH = TestPaths.fixture("component_command.wat")
  BOTH_ENTRIES_PATH = TestPaths.fixture("component_command_beside_downcall.wat")

  def setup
    require_fixture(COMMAND_PATH)
    require_fixture(BOTH_ENTRIES_PATH)
  end

  # @behavior PS-031
  def test_a_command_reads_its_arguments_and_input_and_writes_its_output
    out, _, status = converse(%w[echo hello], " world", target: command)

    assert_equal ["hello world", 0, true], [out, status.exitstatus, status.success?],
                 "Sandbox#open over a command must hand it its arguments and its stdin, hand back its stdout, " \
                 "and end with 0"
  end

  # @behavior PS-032
  def test_a_command_ends_with_the_status_it_gives
    statuses = %w[fail xexit].map { |mode| converse([mode], target: command).last }

    assert_equal [[1, false], [7, false]], statuses.map { |status| [status.exitstatus, status.success?] },
                 "Sandbox#open over a command must end with 1 when the command fails, and with the status it " \
                 "exits with otherwise"
  end

  # @behavior PS-033
  def test_a_command_calls_a_service
    service = Class.new { def each = "called" }.new
    out, = converse(%w[call], target: command.bind("S", service))

    assert_equal "called", out,
                 "a command opened through Sandbox#open must reach a bound Service and read what it answers"
  end

  # @behavior PS-034
  def test_a_command_serves_no_script
    errors = [-> { command.eval("1") }, -> { command.run(:Main) }].map do |verb|
      assert_raises(Kobako::SandboxError, &verb)
    end

    assert_equal %w[#eval #run], errors.map { |error| error.message[/does not support (#\w+)/, 1] },
                 "Sandbox#eval and Sandbox#run over a command must each fail as the operation it does not support"
  end

  # @behavior PS-035
  def test_a_guest_exporting_a_downcall_is_entered_through_it
    sandbox = Kobako::Sandbox.new(wasm_path: BOTH_ENTRIES_PATH)

    assert_nil sandbox.eval("").value,
               "Sandbox#eval over a Guest Binary exporting a command's entry beside its downcall must be " \
               "answered by the downcall"
  end

  private

  def command(**)
    Kobako::Sandbox.new(wasm_path: COMMAND_PATH, **)
  end
end
