# frozen_string_literal: true

module Kobako
  # What one invocation consumed, as Linux's +rusage+ reports a task:
  #
  #   * +wall_time+ — Float seconds from setting the guest up to its run
  #     returning, the span the +timeout+ deadline governs; Service callbacks
  #     count, reading the result and the captures afterwards does not.
  #   * +memory_peak+ — Integer bytes of memory the invocation grew,
  #     against the same baseline as +memory_limit+, and so never past it:
  #     a growth the cap refused raises no peak.
  #   * +cpu_time+ — Float seconds of the wall time the guest ran, with
  #     kobako's work for it. It adds up wall time, so a thread the OS put
  #     aside still counts; it is not the OS's CPU time.
  #   * +delays+ — the waits that held the guest up, by the resource each
  #     waited on, as Linux's delay accounting keeps them: +:io+ for a
  #     socket, an HTTP exchange, or a lookup, +:lock+ for a lock another
  #     run holds, +:gvl+ for taking the GVL back. Each is a frozen
  #     <tt>{count:, total:}</tt>, the total in Float seconds.
  #
  # The wall time less the cpu time is the time the guest was paused. The
  # delays are part of it; the rest is the guest's own sleeps and the Host
  # App's callbacks.
  #
  # Filled on every outcome of a run whose guest was called, traps included,
  # so a Host App that rescues a trap reads from the error's +execution+ how
  # much of the budget the invocation used. A run that failed before its
  # guest was called, setting it up or writing its request, has no
  # +execution+ to read.
  class Usage < Data.define(:wall_time, :memory_peak, :cpu_time, :delays)
  end
end
