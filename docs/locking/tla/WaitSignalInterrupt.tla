---- MODULE WaitSignalInterrupt ----
\* WaitSignal with the wait ending for what woke it and nobody making the call
\* again. A wakeup that raises nothing fails the call.
EXTENDS WaitSignal
====
