---- MODULE HandoffOrphaned ----
\* A guest whose asks stand one inside another, as a guest block a callback
\* calls asks in its turn, and a caller that goes away for good. As it goes,
\* it marks itself gone and puts one answer. With Looks each ask looks for
\* that mark before it waits. Without it, the answer ends the innermost ask
\* alone, and the ask around it waits for a caller that never answers.
\*
\* "level" counts the asks standing. A guest running at a level runs the block
\* of that ask, or its script at none.
EXTENDS Naturals, Sequences

CONSTANTS Depth, Looks

VARIABLES g, level, box, gone
vars == <<g, level, box, gone>>

Init == /\ g = "run"
        /\ level = 0
        /\ box = <<>>
        /\ gone = FALSE

\* The caller answers the ask waiting on it, or has the guest run a block.
Serve == /\ g = "wait" /\ box = <<>> /\ ~gone
         /\ \E reply \in {"answer", "block"} : box' = <<reply>>
         /\ UNCHANGED <<g, level, gone>>

\* The caller goes away, whatever the guest does.
Orphan == /\ ~gone
          /\ gone' = TRUE
          /\ box' = Append(box, "answer")
          /\ UNCHANGED <<g, level>>

\* A guest that finds its caller gone asks nothing. One that looked first may
\* still ask as the caller goes.
Ask == \/ /\ g = "run" /\ level < Depth /\ ~gone
          /\ g' = "ask" /\ UNCHANGED <<level, box, gone>>
       \/ /\ g = "ask"
          /\ g' = "wait" /\ level' = level + 1 /\ UNCHANGED <<box, gone>>

Take == /\ g = "wait" /\ box # <<>> /\ ~(Looks /\ gone)
        /\ box' = Tail(box)
        /\ g' = "run"
        /\ level' = IF Head(box) = "answer" THEN level - 1 ELSE level
        /\ UNCHANGED gone

FindsGone == /\ g = "wait" /\ Looks /\ gone
             /\ g' = "run" /\ level' = level - 1
             /\ UNCHANGED <<box, gone>>

\* A block ends back in its ask, which waits again; the script ends the run.
Return == /\ g = "run"
          /\ g' = IF level = 0 THEN "end" ELSE "wait"
          /\ UNCHANGED <<level, box, gone>>

Finished == g = "end" /\ UNCHANGED vars

Next == Serve \/ Orphan \/ Ask \/ Take \/ FindsGone \/ Return \/ Finished
Spec == Init /\ [][Next]_vars
====
