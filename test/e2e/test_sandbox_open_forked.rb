# frozen_string_literal: true

require "test_helper"

# E2E — a process whose output outlives its run, read once the Host App
# forked: the child holds none of the guest's pipes, so the read ends while
# the child still lives.
class TestE2ESandboxOpenForked < Minitest::Test
  include E2eGuestHelper
  include ChildProcess

  # The guest writes more than a host pipe holds but no more than it and the
  # guest's own pipe buffer hold together, so its run ends with bytes still
  # to move. The child lives until the parent read its stdout to the end, so
  # a child holding the guest's write end leaves both waiting.
  SCRIPT = <<~RUBY
    require "kobako"
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"))
    _, stdout, _, waiter = sandbox.open("-e", "$stdout.write('y' * 73_728)", in: :null, err: :capture)
    waiter.value
    held, release = IO.pipe
    pid = fork do
      release.close
      held.read
      exit!(0)
    end
    held.close
    print stdout.read.bytesize
    release.close
    Process.wait(pid)
  RUBY

  def setup
    super
    require_fork
  end

  # @behavior PS-026
  def test_a_forked_child_holds_none_of_an_ended_process_pipes
    assert_equal "73728", run_ruby(SCRIPT),
                 "Sandbox#open's stdout must read every byte and then the end while a child forked " \
                 "after the process ended still lives"
  end
end
