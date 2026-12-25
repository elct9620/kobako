---- MODULE ForkGateHandlerQueuesBehind ----
\* A trap handler's run queues behind the queued run it interrupted, which is
\* handed the next guest thread and goes on only once the handler returns.
EXTENDS ForkGateHandler
====
