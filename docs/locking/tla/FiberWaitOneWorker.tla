---- MODULE FiberWaitOneWorker ----
\* Callers with no pipe left sleeping on a scheduler's one worker. The first
\* keeps it until the other run is over, and the other's caller stands in
\* line for it as its guest asks for a callback.
EXTENDS FiberWait
====
