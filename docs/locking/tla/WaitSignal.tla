---- MODULE WaitSignal ----
\* What Ruby wakes a Thread for as it waits for a lock without the GVL. One
\* Thread makes two calls that each wait. Ruby may wake it at any moment: a
\* wakeup raises nothing, and an exception stays in Ruby's queue until a check
\* made with the GVL takes it, which is the only way to tell the two apart.
\* The Host App may defer the exception.
\*
\*   Restart    the wait ends, the entry that made the call asks Ruby under the
\*              Host App's own mask, and makes the call again
\*   Interrupt  the wait ends and the call fails
\*   InPlace    the wait takes the GVL where it stands, under a mask of its own
\*              that it lifts to ask Ruby, and keeps what Ruby raised
EXTENDS Naturals

CONSTANTS Design, Wakeups

VARIABLES pc, call, lock, flag, queue, defer, held, intr, out, result,
          maskBroken, pokes, excs
vars == <<pc, call, lock, flag, queue, defer, held, intr, out, result,
          maskBroken, pokes, excs>>

Calls == {1, 2}
Deliverable == queue = 1 /\ ~defer

Init == /\ pc = "enter" /\ call = 1 /\ lock = "busy"
        /\ flag = FALSE /\ queue = 0 /\ defer \in BOOLEAN
        /\ held = 0 /\ intr = FALSE /\ out = "ok"
        /\ result = [c \in Calls |-> "none"]
        /\ maskBroken = FALSE
        /\ pokes = Wakeups /\ excs = 1

\* ---- what Ruby and other Threads do ----
Wakeup == /\ pokes > 0 /\ pc # "done"
          /\ flag' = TRUE /\ pokes' = pokes - 1
          /\ UNCHANGED <<pc, call, lock, queue, defer, held, intr, out, result, maskBroken, excs>>
Raise == /\ excs > 0 /\ pc # "done"
         /\ queue' = 1 /\ flag' = TRUE /\ excs' = excs - 1
         /\ UNCHANGED <<pc, call, lock, defer, held, intr, out, result, maskBroken, pokes>>
Free == /\ lock = "busy" /\ lock' = "free"
        /\ UNCHANGED <<pc, call, flag, queue, defer, held, intr, out, result, maskBroken, pokes, excs>>

\* ---- the call ----
Woken == CASE Design = "Interrupt" -> pc' = "ret" /\ out' = "fail"
           [] Design = "Restart"   -> pc' = "entry" /\ UNCHANGED out
           [] OTHER                -> pc' = "take" /\ UNCHANGED out

Enter == /\ pc = "enter"
         /\ IF flag THEN Woken ELSE pc' = "wait" /\ UNCHANGED out
         /\ UNCHANGED <<call, lock, flag, queue, defer, held, intr, result, maskBroken, pokes, excs>>
Acquire == /\ pc = "wait" /\ lock = "free" /\ pc' = "ret" /\ out' = "ok"
           /\ UNCHANGED <<call, lock, flag, queue, defer, held, intr, result, maskBroken, pokes, excs>>
Signalled == /\ pc = "wait" /\ flag /\ Woken
             /\ UNCHANGED <<call, lock, flag, queue, defer, held, intr, result, maskBroken, pokes, excs>>

\* In place: the wait's own mask defers all, and lifting it to ask takes all.
Take == /\ pc = "take" /\ flag' = FALSE
        /\ IF queue = 1
             THEN /\ queue' = 0 /\ held' = 1 /\ intr' = TRUE
                  /\ maskBroken' = (maskBroken \/ defer)
                  /\ pc' = "ret" /\ out' = "fail"
             ELSE pc' = "wait" /\ UNCHANGED <<queue, held, intr, maskBroken, out>>
        /\ UNCHANGED <<call, lock, defer, result, pokes, excs>>

\* At the entry: no frame of the wait stands, and Ruby is asked as it is.
Entry == /\ pc = "entry" /\ flag' = FALSE
         /\ IF Deliverable
              THEN queue' = 0 /\ result' = [result EXCEPT ![call] = "raised"] /\ pc' = "next"
              ELSE pc' = "enter" /\ UNCHANGED <<queue, result>>
         /\ UNCHANGED <<call, lock, defer, held, intr, out, maskBroken, pokes, excs>>

\* Back to Ruby, which raises what is still queued as the call returns.
Ret == /\ pc = "ret" /\ pc' = "next" /\ intr' = FALSE /\ held' = 0
       /\ queue' = IF Deliverable THEN 0 ELSE queue
       /\ flag' = IF Deliverable THEN FALSE ELSE flag
       /\ result' = [result EXCEPT ![call] = IF held = 1 \/ Deliverable THEN "raised" ELSE out]
       /\ UNCHANGED <<call, lock, defer, out, maskBroken, pokes, excs>>
NextCall == /\ pc = "next"
            /\ IF call = 1 THEN call' = 2 /\ pc' = "enter" /\ lock' = "busy"
                           ELSE pc' = "done" /\ UNCHANGED <<call, lock>>
            /\ UNCHANGED <<flag, queue, defer, held, intr, out, result, maskBroken, pokes, excs>>

Finished == pc = "done" /\ UNCHANGED vars
Next == Enter \/ Acquire \/ Signalled \/ Take \/ Entry \/ Ret \/ NextCall
        \/ Wakeup \/ Raise \/ Free \/ Finished
Spec == Init /\ [][Next]_vars

\* A call fails only by an exception raised into it.
NoSpuriousFailure == \A c \in Calls : result[c] # "fail"
\* What the Host App deferred is not raised.
RespectsHostMask == ~maskBroken
\* What a call took out of Ruby is raised before that call returns.
RaisedByItsCall == pc \in {"next", "enter", "done"} => held = 0
====
