---- MODULE ForkGateHandlerWaitsInside ----
\* A run a handler starts on the forking Thread waits for the fork it
\* interrupted, which goes on only once the handler returns.
EXTENDS ForkGateHandler
====
