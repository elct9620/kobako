---- MODULE ParkLostWake ----
\* A wake that reaches only a thread already asleep. The waker brings the
\* event and wakes between the waiter's look and its sleep, and nothing
\* wakes the sleep that follows.
EXTENDS Park
====
