# frozen_string_literal: true

# What the ext defines of a run's Runtime, and how many guest threads the
# process keeps for its runs, at the Orchestration tier.
module Kobako
  # The Ruby handle of the contract Runtime a Sandbox runs each invocation
  # on, defined by the ext; this file adds only the default Guest Binary
  # path.
  class Runtime # :nodoc:
    # The path is answered whether or not the file exists; from_path is
    # where a missing artifact is refused. A missing +__dir__+ raises
    # SetupError so one rescue around Sandbox.new covers every construction
    # failure.
    def self.default_path
      dir = __dir__ or raise Kobako::SetupError, "Kobako::Runtime.default_path requires __dir__"
      File.expand_path("../../data/kobako.wasm", dir)
    end
  end

  # The most guest threads of this process that carry a run at once: one for
  # each CPU the process may use, and never fewer than two, unless set. A run
  # past them waits its turn.
  def self.max_guest_threads
    Runtime.max_guest_threads
  end

  # Set the most guest threads of this process that carry a run at once.
  # Raising it starts the waiting runs it has room for at once. Lowering it
  # ends no run: the next one waits, and the threads past it end once idle.
  # Raises TypeError for a count that is no Integer, RangeError for a
  # negative one, and ArgumentError for one below two, as a run and a run
  # nested in its callback each stand on a thread.
  def self.max_guest_threads=(count)
    Runtime.max_guest_threads = count
  end
end
