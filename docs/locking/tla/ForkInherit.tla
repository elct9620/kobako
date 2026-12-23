---- MODULE ForkInherit ----
\* What a forked child inherits of a resource its parent lends out and takes
\* back: a guest thread, a pipe to wait on, a place in a count. One holder
\* takes it, stands in line, runs, and ends; the collector lets it go later,
\* since the run's caller may never come back. The child gets a copy of the
\* holder, and of the forking Thread alone.
\*
\* Breaks takes one rule away:
\*   "none"        each rule holds
\*   "takes back"  a process takes back what another lent
\*   "forks"       a fork goes on beside its own Thread's run in line
CONSTANT Breaks
VARIABLES holder, beside, gate, child, shares
vars == <<holder, beside, gate, child, shares>>

\* holder  "none", "line", "run", or "garbage": over, but not collected
\* beside  the holder is another Fiber of the forking Thread
\* gate    whether a fork holds runs back
\* child   "none", then what it still has of the holder: "bare", "garbage",
\*         or "fiber", which goes on in the child
\* shares  the child uses what its parent lent
TypeOK == /\ holder \in {"none", "line", "run", "garbage"}
          /\ beside \in BOOLEAN
          /\ gate \in {"open", "closed"}
          /\ child \in {"none", "bare", "garbage", "fiber"}
          /\ shares \in BOOLEAN

Init == /\ holder = "none"
        /\ beside \in BOOLEAN
        /\ gate = "open"
        /\ child = "none"
        /\ shares = FALSE

\* A Fiber of the forking Thread takes no step while that Thread forks.
Steps == gate = "open" \/ ~beside

Take == /\ Steps
        /\ holder = "none"
        /\ holder' = "line"
        /\ UNCHANGED <<beside, gate, child, shares>>

\* A run meeting the gate closed waits outside it.
Enter == /\ holder = "line"
         /\ gate = "open"
         /\ holder' = "run"
         /\ UNCHANGED <<beside, gate, child, shares>>

End == /\ holder \in {"line", "run"}
       /\ Steps
       /\ holder' = "garbage"
       /\ UNCHANGED <<beside, gate, child, shares>>

Collect == /\ holder = "garbage"
           /\ holder' = "none"
           /\ UNCHANGED <<beside, gate, child, shares>>

\* A run in line on another Thread stays behind, so it keeps no fork back.
InProgress == holder = "run" \/ (holder = "line" /\ beside /\ Breaks # "forks")

Close == /\ gate = "open"
         /\ child = "none"
         /\ ~InProgress
         /\ gate' = "closed"
         /\ UNCHANGED <<holder, beside, child, shares>>

Fork == /\ gate = "closed"
        /\ gate' = "open"
        /\ child' = CASE holder = "none" -> "bare"
                      [] holder = "line" /\ beside -> "fiber"
                      [] OTHER -> "garbage"
        /\ UNCHANGED <<holder, beside, shares>>

\* The child's collector lets the copy of the holder go, which gives back.
ChildCollects == /\ child = "garbage"
                 /\ child' = "bare"
                 /\ shares' = (Breaks = "takes back")
                 /\ UNCHANGED <<holder, beside, gate>>

\* The child's Fiber waits on the pipe, or for the thread, it was lent.
ChildGoesOn == /\ child = "fiber"
               /\ child' = "bare"
               /\ shares' = TRUE
               /\ UNCHANGED <<holder, beside, gate>>

Next == Take \/ Enter \/ End \/ Collect \/ Close \/ Fork
        \/ ChildCollects \/ ChildGoesOn \/ UNCHANGED vars
Spec == Init /\ [][Next]_vars

\* A child uses nothing its parent lent.
Apart == ~shares
====
