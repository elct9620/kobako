---- MODULE ForkInheritWaiting ----
\* A fork beside a run waiting for another Thread's fork. A trap handler of the
\* waiting Thread forks, and the run waits in the child for a fork that stayed
\* behind.
EXTENDS ForkInherit
====
