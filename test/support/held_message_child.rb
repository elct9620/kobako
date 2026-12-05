# frozen_string_literal: true

# A child whose run holds an Interrupt whose message runs another Sandbox,
# through the real guest binary.
#
# The run records what it holds by asking for the message, so the nested run
# starts while the outer one is ending. A hang there leaves no Thread able to
# time it out, so each case is a child the test kills past its lifetime.
module HeldMessageChild
  include ChildProcess

  # Under the GVL mode in ARGV, a Ruby Filesystem raises the Interrupt; the
  # child prints whether a nested run answered and whether the outer one raised
  # that Interrupt.
  SCRIPT = <<~RUBY
    require "kobako"
    gvl = ARGV.fetch(0).to_sym
    answers = []
    loud = Class.new(Interrupt) do
      define_method(:message) do
        answers << Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: gvl).eval("1 + 1").value
        "loud"
      rescue Exception # rubocop:disable Lint/RescueException
        "loud"
      end
    end
    filesystem = Object.new
    filesystem.define_singleton_method(:open) { |*| raise loud }
    filesystem.define_singleton_method(:stat) { |_| File.stat(RbConfig.ruby) }
    sandbox = Kobako::Sandbox.new(wasm_path: ENV.fetch("KOBAKO_WASM"), gvl: gvl).mount("/data", filesystem)
    raised = begin
      sandbox.eval('File.read("/data/note.txt")')
      nil
    rescue Exception => e # rubocop:disable Lint/RescueException
      e
    end
    print [answers.include?(2), raised.is_a?(loud)].inspect
  RUBY

  # What the child prints under +gvl+, or +:deadlocked+ past its lifetime.
  def run_held_message_child(gvl) = run_ruby(SCRIPT, gvl.to_s)
end
