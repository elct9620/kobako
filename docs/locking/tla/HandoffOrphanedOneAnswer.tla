---- MODULE HandoffOrphanedOneAnswer ----
\* A caller that goes away ends the innermost ask alone. The ask around it
\* waits for good, and its run keeps a guest thread and holds back every fork.
EXTENDS HandoffOrphaned
====
