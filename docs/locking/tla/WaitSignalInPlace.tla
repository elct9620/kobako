---- MODULE WaitSignalInPlace ----
\* WaitSignal with the wait asking Ruby where it stands. Its own mask stands
\* over the Host App's, so lifting it raises what the Host App deferred.
EXTENDS WaitSignal
====
