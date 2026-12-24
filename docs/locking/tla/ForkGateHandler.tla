---- MODULE ForkGateHandler ----
\* A trap handler on the Fiber whose run waits for a fork. The waiting run
\* holds a guest thread already, and goes on only once the handler returns.
\* The handler starts a run of its own on that Fiber, or switches away and
\* never comes back, the collector freeing the Fiber later. Both runs share
\* the Fiber's one place at the gate.
\*
\* Breaks takes one rule away:
\*   "none"       each rule holds
\*   "one place"  the first run to end takes the Fiber's place with it
\*   "queues"     the handler's run queues for a guest thread, not refused
\*   "keeps"      a collected run keeps what it held
EXTENDS Naturals

CONSTANT Breaks
VARIABLES threads, free, gate, outer, inner, place
vars == <<threads, free, gate, outer, inner, place>>

\* threads  the guest threads there are; free, those no run holds
\* gate     whether the fork holds runs back
\* outer    "idle", "waits" for the fork, "run", "done", "left" by a handler
\*          that switched away, or "collected"
\* inner    the handler's run: "none", "queued", "waits", "run", "done", or
\*          "refused"
\* place    who the Fiber's place at the gate is held for
TypeOK == /\ threads \in 1..2
          /\ free \in 0..threads
          /\ gate \in {"open", "closed"}
          /\ outer \in {"idle", "waits", "run", "done", "left", "collected"}
          /\ inner \in {"none", "queued", "waits", "run", "done", "refused"}
          /\ place \subseteq {"outer", "inner"}

Init == /\ threads \in 1..2
        /\ free = threads
        /\ gate = "closed"
        /\ outer = "idle"
        /\ inner = "none"
        /\ place = {}

AtGate == IF gate = "closed" THEN "waits" ELSE "run"

Start == /\ outer = "idle"
         /\ outer' = AtGate
         /\ free' = free - 1
         /\ place' = {"outer"}
         /\ UNCHANGED <<threads, gate, inner>>

\* The handler interrupts the wait, at any point until the run goes on.
HandlerStarts ==
  /\ outer = "waits" /\ inner = "none"
  /\ IF free > 0
       THEN /\ inner' = AtGate /\ free' = free - 1
            /\ place' = place \cup {"inner"}
       ELSE /\ inner' = IF Breaks = "queues" THEN "queued" ELSE "refused"
            /\ UNCHANGED <<free, place>>
  /\ UNCHANGED <<threads, gate, outer>>

HandlerTakes == /\ inner = "queued" /\ free > 0
                /\ inner' = AtGate
                /\ free' = free - 1
                /\ place' = place \cup {"inner"}
                /\ UNCHANGED <<threads, gate, outer>>

\* Its run answers, or what Ruby raises stops it as it waits.
HandlerEnds == /\ inner \in {"waits", "run"}
               /\ inner' = "done"
               /\ free' = free + 1
               /\ place' = IF Breaks = "one place" THEN {} ELSE place \ {"inner"}
               /\ UNCHANGED <<threads, gate, outer>>

HandlerLeaves == /\ outer = "waits" /\ inner = "none"
                 /\ outer' = "left"
                 /\ UNCHANGED <<threads, free, gate, inner, place>>

Collect == /\ outer = "left"
           /\ outer' = "collected"
           /\ IF Breaks = "keeps" THEN UNCHANGED <<free, place>>
                                  ELSE free' = free + 1 /\ place' = {}
           /\ UNCHANGED <<threads, gate, inner>>

\* The fork returns, entering who holds the place in the same step.
Open == /\ gate = "closed"
        /\ gate' = "open"
        /\ inner' = IF inner = "waits" THEN "run" ELSE inner
        /\ UNCHANGED <<threads, free, outer, place>>

GoesOn == /\ outer = "waits" /\ gate = "open"
          /\ "outer" \in place
          /\ inner \in {"none", "done", "refused"}
          /\ outer' = "run"
          /\ UNCHANGED <<threads, free, gate, inner, place>>

End == /\ outer = "run"
       /\ outer' = "done"
       /\ free' = free + 1
       /\ place' = place \ {"outer"}
       /\ UNCHANGED <<threads, gate, inner>>

Over == outer \in {"done", "collected"}
Finished == Over /\ gate = "open" /\ UNCHANGED vars

Next == \/ Start \/ HandlerStarts \/ HandlerTakes \/ HandlerEnds
        \/ HandlerLeaves \/ Collect \/ Open \/ GoesOn \/ End \/ Finished
Spec == Init /\ [][Next]_vars

\* A run that is over holds no place a later fork would meet, and no thread.
GivesBack == Over => place = {} /\ free = threads
====
