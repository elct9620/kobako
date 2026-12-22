---- MODULE FiberWaitKeepsThread ----
\* A caller with no pipe left sleeping the whole Thread. Its guest waits for
\* the run of the other Fiber, which the Thread never runs.
EXTENDS FiberWait
====
