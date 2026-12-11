# frozen_string_literal: true

require "test_helper"

# Each Execution names the Sandbox method that ran it, a failed run's
# included, so a reader knows what its value means.
class TestExecutionVerb < Minitest::Test
  include E2eGuestHelper

  # @behavior S-314
  def test_an_execution_names_the_verb_that_ran_it
    sandbox = Kobako::Sandbox.new
    sandbox.preload(code: "Worker = ->(*) { 1 }", name: :Worker)
    _stdin, _stdout, _stderr, waiter = sandbox.open("-e", "exit 0", in: :null, out: :capture, err: :capture)
    raised = assert_raises(Kobako::SandboxError) { sandbox.eval("raise 'x'") }

    assert_equal %i[eval run open eval],
                 [sandbox.eval("1").verb, sandbox.run(:Worker).verb, waiter.value.execution.verb,
                  raised.execution.verb],
                 "Sandbox#eval, #run, and #open must each leave an Execution naming its verb, " \
                 "and an eval that raised must name eval on the error's Execution"
  end
end
