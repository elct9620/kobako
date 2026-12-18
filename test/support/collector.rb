# frozen_string_literal: true

# Waiting for Ruby's collector, which decides when it frees an object nothing
# reaches. A test that leaves an object unreachable waits here rather than
# assume one collection frees it. It asks a WeakRef only once the collections
# are done: asking leaves the object on the stack, where the collector, which
# scans the stack conservatively, may keep it through the next collection.
module Collector
  ROUNDS = 20

  # Of the WeakRefs +refs+, those still alive after ROUNDS full collections.
  def still_reachable(*refs)
    ROUNDS.times { GC.start(full_mark: true, immediate_sweep: true) }
    refs.select(&:weakref_alive?)
  end
end
