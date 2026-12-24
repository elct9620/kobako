---- MODULE ForkInherit ----
\* What a forked child inherits of a resource its parent lends out and takes
\* back: a guest thread, a pipe to wait on, a charge to a count. One holder
\* takes it, is queued, runs, and ends; the collector lets it go later,
\* since the run's caller may never come back. The child gets a copy of the
\* holder, and of the forking Thread alone. Another Thread's fork may be under
\* way meanwhile, which the holder waits for before it runs.
\*
\* Breaks takes one rule away:
\*   "none"        each rule holds
\*   "takes back"  a process takes back what another lent
\*   "forks"       a fork goes on beside its own Thread's queued run
\*   "forks again" a fork goes on beside its own Thread's run waiting for one
CONSTANT Breaks
VARIABLES holder, beside, gate, other, child, shares
vars == <<holder, beside, gate, other, child, shares>>

\* holder  "none", "queued", "waits" for a fork to return, "run", or "garbage":
\*         over, but not collected
\* beside  the holder is the forking Thread's own, on another Fiber or under a
\*         trap handler that forks
\* gate    whether the fork holds runs back
\* other   whether another Thread's fork holds them back
\* child   "none", then what it still has of the holder: "bare", "garbage",
\*         or "goes on", a run that goes on in the child
\* shares  the child uses what its parent lent
TypeOK == /\ holder \in {"none", "queued", "waits", "run", "garbage"}
          /\ beside \in BOOLEAN
          /\ gate \in {"open", "closed"}
          /\ other \in BOOLEAN
          /\ child \in {"none", "bare", "garbage", "goes on"}
          /\ shares \in BOOLEAN

Init == /\ holder = "none"
        /\ beside \in BOOLEAN
        /\ gate = "open"
        /\ other = FALSE
        /\ child = "none"
        /\ shares = FALSE

HeldBack == gate = "closed" \/ other

\* The forking Thread takes no other step while it forks.
Steps == gate = "open" \/ ~beside

Take == /\ Steps
        /\ holder = "none"
        /\ holder' = "queued"
        /\ UNCHANGED <<beside, gate, other, child, shares>>

Enter == /\ holder = "queued"
         /\ Steps
         /\ holder' = IF HeldBack THEN "waits" ELSE "run"
         /\ UNCHANGED <<beside, gate, other, child, shares>>

End == /\ holder \in {"queued", "waits", "run"}
       /\ Steps
       /\ holder' = "garbage"
       /\ UNCHANGED <<beside, gate, other, child, shares>>

Collect == /\ holder = "garbage"
           /\ holder' = "none"
           /\ UNCHANGED <<beside, gate, other, child, shares>>

\* A run waiting on another Thread stays behind, so it keeps no fork back.
Refuses == \/ holder = "run"
           \/ holder = "queued" /\ beside /\ Breaks # "forks"
           \/ holder = "waits" /\ beside /\ Breaks # "forks again"

Close == /\ gate = "open"
         /\ child = "none"
         /\ ~Refuses
         /\ gate' = "closed"
         /\ UNCHANGED <<holder, beside, other, child, shares>>

\* The last fork to return enters the run waiting for it.
EnteredBy(last) == IF holder = "waits" /\ last THEN "run" ELSE holder

Fork == /\ gate = "closed"
        /\ gate' = "open"
        /\ child' = CASE holder = "none" -> "bare"
                      [] holder \in {"queued", "waits"} /\ beside -> "goes on"
                      [] OTHER -> "garbage"
        /\ holder' = EnteredBy(~other)
        /\ UNCHANGED <<beside, other, shares>>

OtherCloses == /\ ~other
               /\ holder # "run"
               /\ other' = TRUE
               /\ UNCHANGED <<holder, beside, gate, child, shares>>

OtherReturns == /\ other
                /\ other' = FALSE
                /\ holder' = EnteredBy(gate = "open")
                /\ UNCHANGED <<beside, gate, child, shares>>

\* The child's collector lets the copy of the holder go, which gives back.
ChildCollects == /\ child = "garbage"
                 /\ child' = "bare"
                 /\ shares' = (Breaks = "takes back")
                 /\ UNCHANGED <<holder, beside, gate, other>>

\* The child's run waits on the pipe, for the thread, or for the fork that its
\* parent has.
ChildGoesOn == /\ child = "goes on"
               /\ child' = "bare"
               /\ shares' = TRUE
               /\ UNCHANGED <<holder, beside, gate, other>>

Next == Take \/ Enter \/ End \/ Collect \/ Close \/ Fork
        \/ OtherCloses \/ OtherReturns
        \/ ChildCollects \/ ChildGoesOn \/ UNCHANGED vars
Spec == Init /\ [][Next]_vars

\* A child uses nothing its parent lent.
Apart == ~shares
====
