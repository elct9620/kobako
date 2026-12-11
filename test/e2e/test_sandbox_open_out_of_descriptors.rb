# frozen_string_literal: true

require "test_helper"

# E2E — Sandbox#open in a process out of host descriptors, a child of its own.
class TestE2ESandboxOpenOutOfDescriptors < Minitest::Test
  include DescriptorChild

  # Open a process with room for its stdin pipe's two ends and no more,
  # printing the status it ended with or the class of what its wait raised;
  # #open itself raising fails the child.
  OPEN_WITH_ROOM_FOR_ONE_PIPE = <<~RUBY
    sandbox = Kobako::Sandbox.new(wasm_path: WASM)
    leave(2)
    _, _, _, waiter = sandbox.open("-e", "1", out: :capture, err: :capture)
    begin
      print waiter.value.exitstatus
    rescue SystemCallError, IOError => e
      print e.class
    end
  RUBY

  # @behavior PS-028
  def test_a_process_the_host_is_out_of_descriptors_for_raises_the_hosts_refusal
    assert_equal "Errno::EMFILE", run_descriptor_child(OPEN_WITH_ROOM_FOR_ONE_PIPE),
                 "Sandbox#open with room for its stdin pipe alone must raise Errno::EMFILE from the waiter, " \
                 "as Open3.popen3 raises the host's refusal"
  end
end
