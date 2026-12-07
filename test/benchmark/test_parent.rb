# frozen_string_literal: true

require "test_helper"

require_relative "../../benchmark/parent"
require_relative "../../benchmark/registry"

# The references that isolate a step by process start their children from
# a small process of their own, so a worker grown by the rows before them
# never slows their forks.
class KobakoBenchParentTest < Minitest::Test
  PARENT = Kobako::Bench::Parent
  PROCESS_REFERENCES = %w[fork spawn kill].freeze

  def test_parent_work_runs_in_another_process
    refute_equal Process.pid, PARENT.work(:Process, :pid).call,
                 "a Parent's work must run in a process apart from the worker that asks for it"
  end

  def test_parent_work_raises_what_its_call_raised
    error = assert_raises(RuntimeError) { PARENT.work(:Process, :no_such_call).call }

    assert_match(/NoMethodError/, error.message, "a failed call in the Parent must fail the reference that asked")
  end

  def test_every_process_reference_starts_from_the_parent
    Dir[Kobako::Bench::ROWS].each { |file| require file }
    local = Kobako::Bench.rows.flat_map do |row|
      row.references.slice(*PROCESS_REFERENCES).reject { |_, reference| reference.work.is_a?(PARENT::Work) }
         .map { |name, _| "#{row.id} #{name}" }
    end

    assert_empty local, "a fork, spawn, or kill reference must start its process from the Parent, not the worker"
  end
end
