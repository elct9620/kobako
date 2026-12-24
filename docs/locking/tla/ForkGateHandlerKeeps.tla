---- MODULE ForkGateHandlerKeeps ----
\* A trap handler switches away from the Fiber whose run waits for a fork, and
\* the collected run keeps its place, so every later fork raises.
EXTENDS ForkGateHandler
====
