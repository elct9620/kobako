---- MODULE GuestThreads ----
\* The guest threads: a fixed pool a process keeps, one for each run in
\* progress. A run past the pool waits in line holding nothing, and a thread
\* a run leaves goes to the first in line in the same step. A run nested in
\* a callback needs a thread while its outer run keeps one, so it is refused
\* where none is free. A Fiber waiting in line leaves its Thread to the
\* Thread's other Fibers.
\*
\* Assumes: a run that started ends, as the tiers below prove.
\*
\* "v" is the victim, a Thread's outermost run. "h", "g" and "k" are hostile
\* runs that repeat for ever and nest; under keepsThread they are Fibers of
\* one Thread.
\*
\* Breaks takes one rule away:
\*   nestedWaits    a nested run waits in line
\*   nestedExceeds  a nested run starts a thread past the pool
\*   noHandoff      a thread left is free to whoever asks next
\*   keepsThread    a Fiber waiting in line keeps its Thread
\*   neverEnds      the hostile runs never end, which is the host app's
EXTENDS Naturals, Sequences, FiniteSets

CONSTANT Breaks
Runs == {"v", "h", "g", "k"}
Pool == 2

VARIABLES pc, line
vars == <<pc, line>>

Threads(r) == CASE pc[r] \in {"running", "nested-waits"} -> 1
                [] pc[r] = "nested" -> 2
                [] OTHER -> 0
Used == Threads("v") + Threads("h") + Threads("g") + Threads("k")
Free == Used < Pool
InLine(r) == \E i \in 1..Len(line) : line[i] = r
\* A Fiber in line keeps its Thread, so no other Fiber of it goes on.
Kept(r) == Breaks = "keepsThread" /\ r # "v" /\ \E f \in Runs \ {"v", r} : InLine(f)

Init == pc = [r \in Runs |-> "idle"] /\ line = <<>>

Started(r) == IF pc[r] = "waits" THEN "running" ELSE "nested"
\* A thread left goes to the first in line, unless the rule is taken away.
Leave(r, to) ==
  IF line # <<>> /\ Breaks # "noHandoff"
    THEN /\ pc' = [pc EXCEPT ![r] = to, ![Head(line)] = Started(Head(line))]
         /\ line' = Tail(line)
    ELSE pc' = [pc EXCEPT ![r] = to] /\ UNCHANGED line

Start(r) == /\ pc[r] = "idle" /\ ~Kept(r)
            /\ IF Free THEN pc' = [pc EXCEPT ![r] = "running"] /\ UNCHANGED line
                       ELSE pc' = [pc EXCEPT ![r] = "waits"] /\ line' = Append(line, r)
Take(r) == /\ Breaks = "noHandoff" /\ InLine(r) /\ Free
           /\ pc' = [pc EXCEPT ![r] = Started(r)]
           /\ line' = SelectSeq(line, LAMBDA x : x # r)
Nest(r) == /\ pc[r] = "running" /\ r # "v" /\ ~Kept(r)
           /\ IF Free \/ Breaks = "nestedExceeds"
                THEN pc' = [pc EXCEPT ![r] = "nested"] /\ UNCHANGED line
                ELSE /\ Breaks = "nestedWaits"
                     /\ pc' = [pc EXCEPT ![r] = "nested-waits"] /\ line' = Append(line, r)
Return(r) == pc[r] = "nested" /\ ~Kept(r) /\ Leave(r, "running")
End(r) == /\ pc[r] = "running" /\ ~Kept(r)
          /\ ~(Breaks = "neverEnds" /\ r # "v")
          /\ Leave(r, "idle")

Next == \E r \in Runs : Start(r) \/ Take(r) \/ Nest(r) \/ Return(r) \/ End(r)
Spec == /\ Init /\ [][Next]_vars /\ WF_vars(Start("v"))
        /\ \A r \in Runs : WF_vars(Take(r)) /\ WF_vars(Return(r)) /\ SF_vars(End(r))

PoolHolds == Used <= Pool
StarvationFreedom == (pc["v"] = "waits") ~> (pc["v"] = "running")
ForwardProgress == (pc["v"] = "running") ~> (pc["v"] = "idle")
====
