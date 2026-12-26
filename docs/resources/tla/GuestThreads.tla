---- MODULE GuestThreads ----
\* The guest threads: a fixed pool a process keeps, one for each run in
\* progress. A run past the pool is queued holding nothing, and a thread a
\* run leaves goes to the first run queued in the same step. A run nested in
\* a callback needs a thread while its outer run keeps one, so it is refused
\* where none is free. A queued run's Fiber leaves its Thread to the
\* Thread's other Fibers. A Fiber suspended as its Thread ended never goes
\* on, so an outermost run that finds no thread free ends its run first.
\*
\* Assumes: a run that started ends, as the tiers below prove. A Fiber dropped
\* on a living Thread, or whose Thread ends while a run is queued, is left to
\* the next run or to Ruby's collector, unhurried.
\*
\* "v" is the victim, a Thread's outermost run. "h", "g" and "k" are hostile
\* runs that repeat for ever and nest; under keepsThread they are Fibers of
\* one Thread.
\*
\* Breaks takes one rule away:
\*   nestedWaits    a nested run is queued
\*   nestedExceeds  a nested run starts a thread past the pool
\*   noHandoff      a thread left is free to whoever asks next
\*   keepsThread    a queued run's Fiber keeps its Thread
\*   endedKeeps     a run of an ended Thread keeps its guest thread
\*   neverEnds      the hostile runs never end, which is the host app's
EXTENDS Naturals, Sequences, FiniteSets

CONSTANT Breaks
Runs == {"v", "h", "g", "k"}
Pool == 2

VARIABLES pc, queue
vars == <<pc, queue>>

Threads(r) == CASE pc[r] \in {"running", "nested-waits", "left"} -> 1
                [] pc[r] = "nested" -> 2
                [] OTHER -> 0
Used == Threads("v") + Threads("h") + Threads("g") + Threads("k")
Free == Used < Pool
Queued(r) == \E i \in 1..Len(queue) : queue[i] = r
\* A queued run's Fiber keeps its Thread, so no other Fiber of it goes on.
Kept(r) == Breaks = "keepsThread" /\ r # "v" /\ \E f \in Runs \ {"v", r} : Queued(f)

Init == pc = [r \in Runs |-> "idle"] /\ queue = <<>>

Started(r) == IF pc[r] = "waits" THEN "running" ELSE "nested"
\* A thread left goes to the first run queued, unless the rule is taken away.
Leave(r, to) ==
  IF queue # <<>> /\ Breaks # "noHandoff"
    THEN /\ pc' = [pc EXCEPT ![r] = to, ![Head(queue)] = Started(Head(queue))]
         /\ queue' = Tail(queue)
    ELSE pc' = [pc EXCEPT ![r] = to] /\ UNCHANGED queue

\* The runs whose Thread ended, which a run finding no thread free ends.
Ended == IF Breaks = "endedKeeps" THEN {} ELSE {r \in Runs : pc[r] = "left"}

Start(r) == /\ pc[r] = "idle" /\ ~Kept(r)
            /\ IF Free THEN pc' = [pc EXCEPT ![r] = "running"] /\ UNCHANGED queue
               ELSE IF Ended # {}
                 THEN /\ pc' = [x \in Runs |-> IF x = r THEN "running"
                                               ELSE IF x \in Ended THEN "idle" ELSE pc[x]]
                      /\ UNCHANGED queue
               ELSE pc' = [pc EXCEPT ![r] = "waits"] /\ queue' = Append(queue, r)
Take(r) == /\ Breaks = "noHandoff" /\ Queued(r) /\ Free
           /\ pc' = [pc EXCEPT ![r] = Started(r)]
           /\ queue' = SelectSeq(queue, LAMBDA x : x # r)
Nest(r) == /\ pc[r] = "running" /\ r # "v" /\ ~Kept(r)
           /\ IF Free \/ Breaks = "nestedExceeds"
                THEN pc' = [pc EXCEPT ![r] = "nested"] /\ UNCHANGED queue
                ELSE /\ Breaks = "nestedWaits"
                     /\ pc' = [pc EXCEPT ![r] = "nested-waits"] /\ queue' = Append(queue, r)
Return(r) == pc[r] = "nested" /\ ~Kept(r) /\ Leave(r, "running")
End(r) == /\ pc[r] = "running" /\ ~Kept(r)
          /\ ~(Breaks = "neverEnds" /\ r # "v")
          /\ Leave(r, "idle")
\* A Service suspends the run's Fiber, and its Thread ends.
LeftSuspended(r) == /\ pc[r] = "running" /\ r # "v" /\ queue = <<>>
                    /\ pc' = [pc EXCEPT ![r] = "left"] /\ UNCHANGED queue

Next == \E r \in Runs : \/ Start(r) \/ Take(r) \/ Nest(r) \/ Return(r) \/ End(r)
                        \/ LeftSuspended(r)
Spec == /\ Init /\ [][Next]_vars /\ WF_vars(Start("v"))
        /\ \A r \in Runs : WF_vars(Take(r)) /\ WF_vars(Return(r)) /\ SF_vars(End(r))

PoolHolds == Used <= Pool
StarvationFreedom == (pc["v"] = "waits") ~> (pc["v"] = "running")
ForwardProgress == (pc["v"] = "running") ~> (pc["v"] = "idle")
====
