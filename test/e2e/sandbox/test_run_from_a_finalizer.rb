# frozen_string_literal: true

require "test_helper"

# E2E — a run a finalizer starts while the run it interrupts has Ruby collect
# garbage for a descriptor, in a child whose host has none left.
class TestE2ERunFromAFinalizer < Minitest::Test
  include DescriptorChild

  # One of the two guest threads stands in a Service until the interrupted run
  # answers. A Thread that ran no Sandbox yet keeps no pipe of its own, so its
  # first run has Ruby collect the Binds, and the finalizers beside them run
  # then. Ruby's own collections are disabled, so no other has them run.
  CHILD = <<~RUBY
    require "async"
    Kobako.max_guest_threads = 2
    go = Queue.new
    arrived = Queue.new
    sandboxed = Array.new(3) { Kobako::Sandbox.new(wasm_path: WASM, gvl: :release, timeout: nil) }
    holder, inner, outer = sandboxed
    holder.bind("Host::Stand", -> { arrived << 1; go.pop })
    standing = Thread.new { holder.eval("Host::Stand.call") }
    arrived.pop

    ANSWERS = []
    FINALIZER = lambda do |_id|
      ANSWERS << inner.eval("40 + 2").value
    rescue Kobako::Error => e
      ANSWERS << e.message
    end
    def make_garbage
      Array.new(8) { Object.new.tap { |object| ObjectSpace.define_finalizer(object, FINALIZER) } } +
        Array.new(8) { Kobako::Filesystem::Bind.new(HOSTS) }
    end

    answers = Thread.new do
      Sync do
        GC.disable
        garbage = make_garbage
        leave(0)
        garbage.clear
        value = outer.eval("1 + 1").value
        [ANSWERS.uniq, value]
      end
    end.value
    go << 1
    standing.join
    print answers.inspect
  RUBY

  # @behavior S-328
  def test_a_run_from_a_finalizer_answers_while_the_run_it_interrupts_looks_for_a_descriptor
    skip "Ruby before 3.4 runs no finalizer as a C extension has it collect" if RUBY_VERSION < "3.4"

    assert_equal "[[42], 2]", run_descriptor_child(CHILD),
                 "with one guest thread free and no descriptor but those of Binds nothing refers to, a Sandbox#eval " \
                 "a finalizer makes as another under Async has Ruby collect them must answer, and then the other must"
  end
end
