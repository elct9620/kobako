---- MODULE ForkInheritTakesBack ----
\* A process taking back what another lent. The child's collector puts the
\* parent's pipe in the child's own slot, and each reads the other's wakes.
EXTENDS ForkInherit
====
