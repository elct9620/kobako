---- MODULE Gvl ----
\* GVL: callers of runs whose guests never help, beside a Thread that needs
\* it again and again. A caller gives a turn up each quantum, counted from
\* when it took the GVL, and looks at its mailbox once before that.
\* A caller under :release waits with no GVL, which is the "hold" case less.
\*
\* Assumes: time passes, a runnable Thread runs, CRuby serves its queue in
\* order, other locks are let go, host app code returns. No guest step is fair.
\*
\* Breaks takes one rule away:
\*   kept         the caller waits with no limit, as today
\*   guestYields  it yields only where its guest reaches a tick
\*   restarts     the quantum starts again with each message
\*   timeFirst    the time is judged before the mailbox is looked at
EXTENDS Naturals, Sequences

CONSTANT Breaks
Callers == {"c", "d"}
Threads == Callers \cup {"v"}

VARIABLES gvl, queue, phase, mail, tick
vars == <<gvl, queue, phase, mail, tick>>

Init == gvl = "none" /\ queue = <<>> /\ phase = "fresh" /\ mail = {} /\ tick = FALSE
Ask(t) == /\ gvl # t /\ \A i \in 1..Len(queue) : queue[i] # t
          /\ queue' = Append(queue, t) /\ UNCHANGED <<gvl, phase, mail, tick>>
Take == /\ gvl = "none" /\ queue # <<>>
        /\ gvl' = Head(queue) /\ queue' = Tail(queue)
        /\ phase' = "fresh" /\ tick' = FALSE /\ UNCHANGED mail
Looks == /\ gvl \in Callers /\ phase = "fresh"
         /\ Breaks = "timeFirst" => gvl \notin mail
         /\ phase' = "runs" /\ mail' = mail \ {gvl} /\ UNCHANGED <<gvl, queue, tick>>
Expires == /\ gvl \in Callers /\ Breaks # "kept"
           /\ phase = "runs" \/ (Breaks = "timeFirst" /\ phase = "fresh")
           /\ phase' = "over" /\ UNCHANGED <<gvl, queue, mail, tick>>
Says(c) == /\ c \notin mail
           /\ mail' = mail \cup {c} /\ UNCHANGED <<gvl, queue, phase, tick>>
Serves == /\ gvl \in Callers /\ phase = "runs" /\ gvl \in mail
          /\ mail' = mail \ {gvl}
          /\ phase' = IF Breaks = "restarts" THEN "fresh" ELSE phase
          /\ UNCHANGED <<gvl, queue, tick>>
Ticks == /\ Breaks = "guestYields" /\ gvl \in Callers /\ ~tick
         /\ tick' = TRUE /\ UNCHANGED <<gvl, queue, phase, mail>>
Yields == /\ gvl \in Callers /\ phase = "over"
          /\ Breaks = "guestYields" => tick
          /\ queue' = Append(queue, gvl) /\ gvl' = "none"
          /\ phase' = "fresh" /\ UNCHANGED <<mail, tick>>
VictimDone == /\ gvl = "v"
              /\ gvl' = "none" /\ UNCHANGED <<queue, phase, mail, tick>>
Next == \/ Take \/ Looks \/ Expires \/ Serves \/ Ticks \/ Yields \/ VictimDone
        \/ (\E t \in Threads : Ask(t)) \/ \E c \in Callers : Says(c)
Spec == /\ Init /\ [][Next]_vars
        /\ WF_vars(Take) /\ WF_vars(Looks) /\ WF_vars(Expires) /\ WF_vars(Yields)
        /\ WF_vars(VictimDone) /\ WF_vars(Ask("v")) /\ WF_vars(Ask("c"))

StarvationFreedom == []<>(gvl = "v")
ForwardProgress == \A c \in Callers : (gvl = c) ~> (gvl # c)
Served == ("c" \in mail) ~> ("c" \notin mail)
====
