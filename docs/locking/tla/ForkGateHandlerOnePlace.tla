---- MODULE ForkGateHandlerOnePlace ----
\* A trap handler's run ends and takes the Fiber's place at the gate with it,
\* so the run it interrupted waits for a fork that returned already.
EXTENDS ForkGateHandler
====
