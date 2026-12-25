---- MODULE ForkGateHandler ----
\* A trap handler on the Fiber whose run waits, for a fork or for a guest
\* thread before it. The waiting run holds a guest thread, or is handed the
\* next one first, and goes on only once the handler returns. The handler
\* starts a run of its own on that Fiber, or switches away from one waiting
\* for a fork and never comes back, the collector freeing the Fiber later.
\* Both runs share the Fiber's one place at the gate. A handler on the forking
\* Thread, a finalizer, or a hook of the fork's starts one more, inside the
\* fork, which goes on only once that run returns.
\*
\* Breaks takes one rule away:
\*   "none"           each rule holds
\*   "one place"      the first run to end takes the Fiber's place with it
\*   "queues"         the handler's run queues for a guest thread, not refused
\*   "queues behind"  it does so behind a queued run alone
\*   "keeps"          a collected run keeps what it held
\*   "waits inside"   a run inside the fork waits for it, not refused
EXTENDS Naturals

CONSTANT Breaks
VARIABLES threads, others, free, gate, outer, inner, place, inside
vars == <<threads, others, free, gate, outer, inner, place, inside>>

\* threads  the guest threads there are; others, those other Threads' runs
\*          hold; free, those no run holds
\* gate     whether the fork holds runs back
\* outer    "idle", "queued" for a guest thread, "handed" one, "waits" for the
\*          fork, "run", "done", "left" by a handler that switched away, or
\*          "collected"
\* inner    the handler's run: "none", "queued", "waits", "run", "done", or
\*          "refused"
\* place    who the Fiber's place at the gate is held for
\* inside   the run on the forking Thread: "none", "waits" for the fork, or
\*          "refused"
TypeOK == /\ threads \in 1..2
          /\ others \in 0..threads
          /\ free \in 0..threads
          /\ gate \in {"open", "closed"}
          /\ outer \in {"idle", "queued", "handed", "waits", "run", "done",
                        "left", "collected"}
          /\ inner \in {"none", "queued", "waits", "run", "done", "refused"}
          /\ place \subseteq {"outer", "inner"}
          /\ inside \in {"none", "waits", "refused"}

Init == /\ threads \in 1..2
        /\ others \in 0..threads
        /\ free = threads - others
        /\ gate = "closed"
        /\ outer = "idle"
        /\ inner = "none"
        /\ place = {}
        /\ inside = "none"

AtGate == IF gate = "closed" THEN "waits" ELSE "run"

Start == /\ outer = "idle"
         /\ IF free > 0
              THEN /\ outer' = AtGate /\ free' = free - 1
                   /\ place' = {"outer"}
              ELSE /\ outer' = "queued"
                   /\ UNCHANGED <<free, place>>
         /\ UNCHANGED <<threads, others, gate, inner>>

\* Another Thread's run waits at the gate too, and ends once it goes on. The
\* thread it leaves goes to the first run queued, which is never the
\* handler's.
OtherEnds == /\ others > 0 /\ gate = "open"
             /\ others' = others - 1
             /\ IF outer = "queued"
                  THEN outer' = "handed" /\ UNCHANGED free
                  ELSE free' = free + 1 /\ UNCHANGED outer
             /\ UNCHANGED <<threads, gate, inner, place>>

QueuesHere == \/ Breaks = "queues"
              \/ Breaks = "queues behind" /\ outer \in {"queued", "handed"}

\* The handler interrupts the wait, at any point until the run goes on.
HandlerStarts ==
  /\ outer \in {"queued", "handed", "waits"} /\ inner = "none"
  /\ IF free > 0
       THEN /\ inner' = AtGate /\ free' = free - 1
            /\ place' = place \cup {"inner"}
       ELSE /\ inner' = IF QueuesHere THEN "queued" ELSE "refused"
            /\ UNCHANGED <<free, place>>
  /\ UNCHANGED <<threads, others, gate, outer>>

HandlerTakes == /\ inner = "queued" /\ free > 0
                /\ inner' = AtGate
                /\ free' = free - 1
                /\ place' = place \cup {"inner"}
                /\ UNCHANGED <<threads, others, gate, outer>>

\* Its run answers, or what Ruby raises stops it as it waits.
HandlerEnds == /\ inner \in {"waits", "run"}
               /\ inner' = "done"
               /\ free' = free + 1
               /\ place' = IF Breaks = "one place" THEN {} ELSE place \ {"inner"}
               /\ UNCHANGED <<threads, others, gate, outer>>

HandlerLeaves == /\ outer = "waits" /\ inner = "none"
                 /\ outer' = "left"
                 /\ UNCHANGED <<threads, others, free, gate, inner, place>>

Collect == /\ outer = "left"
           /\ outer' = "collected"
           /\ IF Breaks = "keeps" THEN UNCHANGED <<free, place>>
                                  ELSE free' = free + 1 /\ place' = {}
           /\ UNCHANGED <<threads, others, gate, inner>>

\* The forking Thread starts a run before its fork returned.
StartsInside == /\ gate = "closed" /\ inside = "none"
                /\ inside' = IF Breaks = "waits inside" THEN "waits" ELSE "refused"
                /\ UNCHANGED <<threads, others, free, gate, outer, inner, place>>

\* The fork returns, entering who holds the place in the same step.
Open == /\ gate = "closed" /\ inside # "waits"
        /\ gate' = "open"
        /\ inner' = IF inner = "waits" THEN "run" ELSE inner
        /\ UNCHANGED <<threads, others, free, outer, place>>

HandlerReturned == inner \in {"none", "done", "refused"}

\* A run handed a thread takes it and comes to the gate.
TakesHanded == /\ outer = "handed" /\ HandlerReturned
               /\ outer' = AtGate
               /\ place' = place \cup {"outer"}
               /\ UNCHANGED <<threads, others, free, gate, inner>>

GoesOn == /\ outer = "waits" /\ gate = "open"
          /\ "outer" \in place
          /\ HandlerReturned
          /\ outer' = "run"
          /\ UNCHANGED <<threads, others, free, gate, inner, place>>

End == /\ outer = "run"
       /\ outer' = "done"
       /\ free' = free + 1
       /\ place' = place \ {"outer"}
       /\ UNCHANGED <<threads, others, gate, inner>>

Over == outer \in {"done", "collected"}
Finished == Over /\ gate = "open" /\ others = 0 /\ UNCHANGED vars

OnGate == \/ Start \/ OtherEnds \/ HandlerStarts \/ HandlerTakes \/ HandlerEnds
          \/ HandlerLeaves \/ Collect \/ Open \/ TakesHanded \/ GoesOn \/ End
Next == (OnGate /\ UNCHANGED inside) \/ StartsInside \/ Finished
Spec == Init /\ [][Next]_vars

\* A run that is over holds no place a later fork would meet, and no thread.
GivesBack == Over => place = {} /\ free = threads - others
====
