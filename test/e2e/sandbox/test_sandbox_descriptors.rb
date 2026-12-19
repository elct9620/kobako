# frozen_string_literal: true

require "test_helper"

# E2E — what a sandbox's default open-file cap leaves the host app, in a
# child whose host holds 256 descriptors at most.
class TestE2ESandboxDescriptors < Minitest::Test
  include DescriptorChild

  # Each file a script opens beneath a Bind holds one host descriptor.
  OPENS = <<~GUEST.freeze
    opened = []
    begin
      300.times { |at| opened << File.open("/b0/d" + at.to_s + "/note.txt") }
    rescue #{GuestBuild.open_file_cap_refusal}
    end
    opened.size
  GUEST

  CASE = <<~RUBY.freeze
    root = make_tree("b0", count: 300)
    sandboxed = Kobako::Sandbox.new(wasm_path: WASM).mount("/b0", Kobako::Filesystem::Bind.new(root))
    held = []
    opened = sandboxed.eval(#{OPENS.inspect}).value
    begin
      100.times { held << File.open(File::NULL) }
    rescue Errno::EMFILE
    end
    print [opened, held.size].inspect
  RUBY

  # @behavior S-248
  def test_the_default_open_file_cap_leaves_the_host_app_its_descriptors
    assert_equal "[12, 100]", run_descriptor_child(CASE),
                 "a script under the default open-file cap must open 12 files beneath a Bind, and the Host App " \
                 "100 more after it"
  end

  # Both runs stand in their Service before either goes on, so each caller
  # waits for its guest at once with the other.
  AT_ONCE = <<~RUBY.freeze
    #{ChildProcess::BLOCKER}
    queue = Queue.new
    blocker = BlocksUntilFilled.new(queue)
    sandboxed = Kobako::Sandbox.new(wasm_path: WASM, gvl: :release).bind("Blocker", blocker)
    leave(0)
    runs = Array.new(2) { |at| Thread.new { sandboxed.eval("Blocker.wait; \#{at}").value } }
    arrived = Array.new(2) { blocker.await_arrival }
    2.times { queue << 1 }
    print [arrived, runs.map(&:value)].inspect
  RUBY

  # @behavior S-284
  def test_runs_at_once_on_a_host_out_of_descriptors_each_answer
    assert_equal "[[true, true], [0, 1]]", run_descriptor_child(AT_ONCE),
                 "two Sandbox#eval runs with gvl: :release in progress at once, in a process with no " \
                 "descriptor free, must each answer"
  end
end
