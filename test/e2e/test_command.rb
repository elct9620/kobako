# frozen_string_literal: true

require "test_helper"
require "support/process_conversation"

# E2E — Sandbox#open runs a command, a Guest Binary that exports a program's
# own entry and serves no script.
class TestE2ECommand < Minitest::Test
  include ProcessConversation

  COMMAND_PATH = TestPaths.fixture("component_command.wat")
  BOTH_ENTRIES_PATH = TestPaths.fixture("component_command_beside_downcall.wat")

  PREVIEW1_COMMAND_PATH = TestPaths.fixture("minimal_command_alone.wat")

  def setup
    [COMMAND_PATH, BOTH_ENTRIES_PATH, PREVIEW1_COMMAND_PATH].each { |path| require_fixture(path) }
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

    assert_equal %w[#eval #run], errors.map { |error| error.message[/(#\w+) cannot run; start it with #open/, 1] },
                 "Sandbox#eval and Sandbox#run over a command must each fail naming Sandbox#open as what starts it"
  end

  # @behavior PS-035
  def test_a_guest_exporting_a_downcall_is_entered_through_it
    sandbox = Kobako::Sandbox.new(wasm_path: BOTH_ENTRIES_PATH)

    assert_nil sandbox.eval("").value,
               "Sandbox#eval over a Guest Binary exporting a command's entry beside its downcall must be " \
               "answered by the downcall"
  end

  # @behavior PS-036
  def test_a_preview1_command_reads_a_mount_through_its_policy
    endings = [->(_, _) { true }, ->(_, _) { false }].map do |policy|
      out, _, status = converse([], target: preview1_command_over_note(&policy))
      [out, status.exitstatus]
    end

    assert_equal [["kept", 0], ["", 1]], endings,
                 "Sandbox#open over a core module exporting _start alone must run it over a Mount, and end " \
                 "with 1 once the Mount's Policy refuses the file it opens"
  end

  # @behavior PS-037
  def test_a_command_never_asking_for_its_preamble_refuses_a_critical_flag
    _, stdout, _, waiter = command.flag(:no_such_flag).open("echo", "ran", in: :null, err: :capture)
    output = within("the refused command's output and its end") { stdout.read }
    refusal = assert_raises(Kobako::UnsupportedFlagError) { waiter.value }

    assert_equal ["", true], [output, refusal.message.include?("no_such_flag")],
                 "Sandbox#open over a command importing no preamble must fail with UnsupportedFlagError naming " \
                 "the critical flag before the command writes anything"
  ensure
    stdout&.close
  end

  private

  def command(**)
    Kobako::Sandbox.new(wasm_path: COMMAND_PATH, **)
  end

  def preview1_command_over_note(&block)
    Kobako::Sandbox.new(wasm_path: PREVIEW1_COMMAND_PATH)
                   .mount("/", Kobako::Filesystem::Tmpfs.new("note.txt" => "kept"), access: :read, &block)
  end
end
