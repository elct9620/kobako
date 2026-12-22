---- MODULE FiberWait ----
\* Two runs on Fibers of one Thread, each caller waiting for its guest. The
\* guest of "a" goes on only once the run of "b" is over, and the guest of "b"
\* asks its caller for a callback before it ends. A wait on a pipe leaves the
\* Thread to the other Fiber.
\*
\*   Pipes    how many pipes the process has descriptors for
\*   Without  what a run with no pipe left does:
\*              refused      it raises before its guest starts
\*              keepsThread  its caller sleeps the whole Thread
\*              offloaded    the scheduler runs its sleep on a worker
\*   Workers  how many sleeps the scheduler runs at once
EXTENDS Naturals, FiniteSets

CONSTANTS Pipes, Without, Workers
Fibers == {"a", "b"}

VARIABLES c, g, msg, how
vars == <<c, g, msg, how>>

Init == /\ c = [f \in Fibers |-> "start"]
        /\ g = [f \in Fibers |-> "idle"]
        /\ msg = [f \in Fibers |-> "none"]
        /\ how = [f \in Fibers |-> "none"]

Over(f) == c[f] = "refused" \/ g[f] = "end"
Waiting(w) == {f \in Fibers : c[f] = "wait" /\ how[f] = w}
Piped == {f \in Fibers : how[f] = "pipe" /\ c[f] # "end"}
\* The Thread runs a Fiber unless another sleeps the whole of it.
Runs(f) == Waiting("keepsThread") \ {f} = {}
\* A sleep to offload stands in line until a worker is free.
Asks(w) == IF w = "offloaded" THEN "line" ELSE "wait"

Start(f) ==
  /\ c[f] = "start" /\ Runs(f) /\ UNCHANGED msg
  /\ IF Cardinality(Piped) >= Pipes /\ Without = "refused"
       THEN c' = [c EXCEPT ![f] = "refused"] /\ UNCHANGED <<g, how>>
       ELSE LET w == IF Cardinality(Piped) < Pipes THEN "pipe" ELSE Without IN
              /\ how' = [how EXCEPT ![f] = w]
              /\ c' = [c EXCEPT ![f] = Asks(w)]
              /\ g' = [g EXCEPT ![f] = "work"]
Offload(f) == /\ c[f] = "line" /\ Cardinality(Waiting("offloaded")) < Workers
              /\ c' = [c EXCEPT ![f] = "wait"] /\ UNCHANGED <<g, msg, how>>
Serve(f) ==
  /\ c[f] = "wait" /\ msg[f] # "none" /\ Runs(f) /\ UNCHANGED how
  /\ msg' = [msg EXCEPT ![f] = "none"]
  /\ IF msg[f] = "job"
       THEN c' = [c EXCEPT ![f] = Asks(how[f])] /\ g' = [g EXCEPT ![f] = "served"]
       ELSE c' = [c EXCEPT ![f] = "end"] /\ UNCHANGED g

Says(f, m, to) == /\ msg' = [msg EXCEPT ![f] = m] /\ g' = [g EXCEPT ![f] = to]
                  /\ UNCHANGED <<c, how>>
Guest == \/ g["a"] = "work" /\ Over("b") /\ Says("a", "done", "end")
         \/ g["b"] = "work" /\ Says("b", "job", "parked")
         \/ g["b"] = "served" /\ Says("b", "done", "end")

\* Every run answered or was refused; stuttering here is no deadlock.
Finished == (\A f \in Fibers : c[f] \in {"end", "refused"}) /\ UNCHANGED vars
Next == Guest \/ Finished \/ \E f \in Fibers : Start(f) \/ Offload(f) \/ Serve(f)
Spec == Init /\ [][Next]_vars
====
