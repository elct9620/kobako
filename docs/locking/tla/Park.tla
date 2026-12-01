---- MODULE Park ----
\* One thread waiting for an event, sleeping through its frontend's parker.
\* The waiter stands where a signal of its task wakes it, looks, and sleeps
\* where it found nothing. A waker brings the event, then wakes the waiter. A
\* signal may land at any moment, and wakes a waiter that stands.
\*
\*   KeepsWake      a wake that comes before the sleep ends that sleep at
\*                  once; otherwise it wakes only a thread already asleep
\*   StandsFirst    the waiter stands before it looks; otherwise only once it
\*                  found nothing
\*   Brings         whether a waker ever brings the event
\*   Signals        whether a signal ever lands
CONSTANTS KeepsWake, StandsFirst, Brings, Signals

VARIABLES w, k, event, woken, stands, signal
vars == <<w, k, event, woken, stands, signal>>

Init == /\ w = "start"
        /\ k = IF Brings THEN "bring" ELSE "done"
        /\ event = FALSE
        /\ woken = FALSE
        /\ stands = FALSE
        /\ signal = FALSE

\* What a wake leaves the waiter: kept until its next sleep, or lost unless
\* it sleeps already.
Woken == IF KeepsWake THEN TRUE ELSE woken \/ w = "asleep"

Waiter ==
  \/ w = "start" /\ w' = "look" /\ stands' = StandsFirst
     /\ UNCHANGED <<k, event, woken, signal>>
  \/ w = "look" /\ (event \/ signal) /\ w' = "end"
     /\ UNCHANGED <<k, event, woken, stands, signal>>
  \/ w = "look" /\ ~(event \/ signal) /\ w' = (IF stands THEN "park" ELSE "stand")
     /\ UNCHANGED <<k, event, woken, stands, signal>>
  \/ w = "stand" /\ w' = "park" /\ stands' = TRUE
     /\ UNCHANGED <<k, event, woken, signal>>
  \/ w = "park" /\ woken /\ woken' = FALSE /\ w' = "look"
     /\ UNCHANGED <<k, event, stands, signal>>
  \/ w = "park" /\ ~woken /\ w' = "asleep"
     /\ UNCHANGED <<k, event, woken, stands, signal>>
  \/ w = "asleep" /\ woken /\ woken' = FALSE /\ w' = "look"
     /\ UNCHANGED <<k, event, stands, signal>>

Waker ==
  \/ k = "bring" /\ event' = TRUE /\ k' = "wake"
     /\ UNCHANGED <<w, woken, stands, signal>>
  \/ k = "wake" /\ woken' = Woken /\ k' = "done"
     /\ UNCHANGED <<w, event, stands, signal>>

\* A signal wakes only a waiter that stands, as its task knows no other.
Signal == /\ Signals /\ ~signal /\ signal' = TRUE
          /\ woken' = IF stands THEN Woken ELSE woken
          /\ UNCHANGED <<w, k, event, stands>>

\* The wait ended; stuttering here is no deadlock.
Finished == w = "end" /\ UNCHANGED vars

Next == Waiter \/ Waker \/ Signal \/ Finished
Spec == Init /\ [][Next]_vars

\* A wait ends only for the event or a signal.
EndsForCause == w = "end" => (event \/ signal)
====
