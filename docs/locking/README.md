# Locking

Locking holds the order every lock is taken in, across the Contexts and the Frontends. It is for maintainers changing a lock, a wait, or what a call holds while it calls out.

| Piece | Lives in |
|---|---|
| the tiers, the lock groups, the edges between them | this document |
| one group's own order | its Context's Lock Order section |
| the models that check both | [`tla/`](tla/) |
| what a Host App must not do | [`guides/concurrency.md`](../guides/concurrency.md) |

A lock confined to one type keeps its rule in that type's doc comment.

## Three Tiers

Every lock sits in one of three tiers. A thread holding one tier waits only for a lower one.

```
+----------------------+
| sleeping locks (a)   |
+----------------------+
           | callback takes
           v
+----------------------+
| GVL (b)              |
+----------------------+
           | holds briefly
           v
+----------------------+
| other locks (c)      |
+----------------------+
```

- (a) `i_rwsem`, `rename_mutex`, an Overlay entry's copy-up lock, and a dentry in lookup. The callbacks here are a Ruby Filesystem's method and a mount's block, which take the GVL while the run holds one of these.
- (b) Ruby's GVL. A thread holding it may take a sleeping lock that is free, but sleeps without it, through the registered `Parker`. A run's caller waiting for its guest under `:hold` gives it up each quantum, holding no lock at all.
- (c) Every other lock. It never calls Ruby and never sleeps through the `Parker`.

### GVL Modes

The GVL decides which runs contend for a lock, so every rule here holds in both modes.

| Mode | Runs contend |
|---|---|
| `:hold` | while one waits, calls back, or its caller gives the GVL up |
| `:release` | at any moment |

Under `:hold` each caller hands the GVL over each quantum, so long guests overlap. Under `:release` each run drops it while its guest runs.

### Run Threads

A run's guest stands on a thread of its own, and its caller serves what the guest needs of Ruby. The two take turns, but for the caller's yield, which holds nothing the guest takes. So the models treat one run as one thread.

| Thread | Holds | Waits for |
|---|---|---|
| the guest's | the Wasm frames, and the sleeping locks the run takes | its caller's answer to a callback |
| the caller's | the GVL for a callback, or a quantum as it waits under `:hold` | the guest's next callback or its end |

A deadline or an interrupt stops a run at these points.

| Stop | Reaches the guest |
|---|---|
| a deadline, or the run's interrupt | at its next wait, or within an epoch tick as it computes |
| what Ruby raises into the caller | as the run's interrupt, once the caller holds the GVL |

One thread per process ticks the epoch, and only while a run is in progress. It sleeps holding nothing, and the first run to start wakes it.

Some contention shows only under `:release` or a long `:hold` run, such as a `..` meeting a rename on a shared Filesystem. It is a lock's scope showing, not the GVL's.

#### Lock Owners

A lock knows its owner by the run, never by the thread carrying it out. Some runs share the owner of another run.

| Run | Owns locks as |
|---|---|
| nested in a callback | the callback's run |
| in a trap handler, as its Fiber's run waits for a fork | the waiting run |
| on another Fiber of the Thread | the run in progress there, as CRuby's Mutex judges |
| one whose waits a Fiber scheduler takes | itself |

So a nested run asking for its own run's lock is answered, never left waiting. The caller returns only once its guest ends, and `Handoff.tla` checks both. A resumed run whose waits a scheduler takes waits until its deadline, which `HandoffResumedScheduled` reaches.

#### Idle Threads

A guest's thread waits idle for the next run, and ends once ten seconds pass, as tokio's blocking pool keeps one. A run that takes it at that moment must still get its job run, or the run waits forever. A thread rejoins the idle list before its caller hears the run ended. So a caller that runs again at once takes it rather than starting another. A run waiting for a thread is handed it instead.

```
guest thread           idle list            run
     |  limit passes (a)   |                  |
     |                     |  take (b)        |
     |                     |<-----------------|
     |  still listed? (c)  |                  |
     |-------------------->|                  |
     |<--------------------|  hand job        |
     |  wait for job (d)   |<-----------------|
```

- (a) The thread stops waiting for a job.
- (b) The run takes a thread off the list under the list's lock.
- (c) The thread asks under the same lock, so leaving and being taken never both happen. A thread still listed leaves and ends.
- (d) A thread already taken waits for the job it was handed.

`HandoffIdle.tla` checks the one-lock decision, and `HandoffIdleUnlocked.tla` reaches the wait on a job nobody runs.

## Lock Groups

Each lock belongs to one lock group, and the groups form an order with no cycle. So a group is checked alone, and only the edges between groups are checked together. `GroupOrder.tla` lists every lock a thread can wait on and every edge.

| Group | Holds | Tier |
|---|---|---|
| vfs | `i_rwsem`, `rename_mutex`, the copy-up lock, a dentry in lookup | sleeping |
| ruby | the GVL | GVL |
| dcache | an inode's dentry, the dentry tables, the rename lock, a dentry's state, the LRU | other |
| fsi | a Filesystem's own state | other |
| gate | a fork's closed gate | sleeping |
| netg | the guest's open sockets, a request's charge and header lists | other |
| request | an exchange's or a lookup's future | other |
| sock | a socket's state, an exchange's state, a request body's buffer, a host pipe's buffer | other |

The leaf groups take nothing beyond one another, except init, whose initializers build a Filesystem's dentry cache.

| Leaf group | Holds |
|---|---|
| mem, lockprim, sched | the memory budget and inode numbers, a semaphore's state, the waiters and a task's state |
| cache | the wasmtime caches, the directories Binds keep, the descriptors a forked child closes |
| init | a one-time initializer |
| mock, resolv, rleaf | the network Mock, a resolver's waker, the reactor's queues |
| sdk | the Rust SDK's registry and Handle tables |
| runs | the runs in progress or awaiting their start, each one's state, a Sandbox's waiting count |
| trace | a sampled run's trace, and the spans a call holds until it closes |

### Group Order

The Filesystem and network groups meet only at the GVL, since a guest under `:hold` makes its network calls holding it. The reactor never takes the GVL or a request's future, so nothing leads back.

```
+----------+  callback  +----------+  holds  +----------+
| vfs      |----------->| ruby     |-------->| netg     |
+----------+            +----------+         +----------+
      |                                            |
      | holds                                      | polls
      v                                            v
+------------------+                         +----------+
| dcache, fsi (a)  |                         | request  |
+------------------+                         +----------+
                                                   |
                                                   | drives
                                                   v
                                             +----------+
                                             | sock     |
                                             +----------+
```

- (a) Each taken under vfs on its own; ruby takes a few of their locks without waiting too.

Every arrow means "takes the lower group while holding the upper", and every group ends in the leaf groups.

## Group Edges

A group edge is an edge that leaves a group. Each states what the group holds as it crosses, since a model that hides the crossing hides any cycle through it.

| Edge | Held while crossing | Rule kept |
|---|---|---|
| vfs to ruby | a sleeping lock | release before wait |
| ruby to netg, request | the GVL, under `:hold` | a request's future never calls Ruby |
| netg to request | the guest's open socket | a future never re-locks its own `task_future` |
| request to sock | the request's `task_future` | a socket takes only leaf locks |
| ruby to sock | the GVL, under `:hold` | a socket takes only leaf locks |
| netg to sock | the guest's open socket | a socket takes only leaf locks |
| sock to cache | a host pipe's buffer, as it lets its host pipe go | the descriptors a forked child closes take nothing |
| gate to ruby, runs, cache | the closed gate | the gate closes beside no run, and a waiter holds nothing |

### Release Before Wait

A thread holding the GVL that must wait for a sleeping lock sleeps without the GVL. The `Parker` the Ruby gem registers does this for every sleep, under [`:hold`](../guides/concurrency.md#gvl-modes) too. There a guest's thread has its caller give the GVL up for the sleep.

A sleeping thread holds no GVL, so the sleep itself crosses no edge. [Sleep and Wake](#sleep-and-wake) sets how each thread sleeps, and [Wait States](#wait-states) what ends a wait Ruby wakes.

```
Thread A        i_rwsem       Thread B          GVL
   | holds         |              |               |
   |-------------->|              |               |
   |               | asks         |               |
   |               |<-------------|               |
   |               |              | gives up      |
   |               |              |-------------->|
   | callback takes GVL           |               |
   |--------------------------------------------->|
   | releases      |              |               |
   |-------------->|              |               |
   |               | wakes        |               |
   |               |------------->|               |
```

Without it, thread B keeps the GVL that thread A's callback needs, and each waits on the other. `VfsCallbackHoldingGvl.tla` reaches that deadlock.

### Sleep and Wake

A wait looks, then sleeps where it found nothing, and whoever brings what it waits for wakes that thread. Both go through the thread's parker, as a Linux task sleeps in `schedule` and is woken by `wake_up_process`. Whoever owns the thread says how it sleeps.

```
+------------+  parks     +------------+  sleeps as  +-----------+
| waiter (a) |----------->| parker (c) |------------>| owner (d) |
+------------+            +------------+             +-----------+
                                ^
+------------+  unparks         |
| waker (b)  |------------------+
+------------+
```

- (a) A lock's slow path, a poll, or a walk waiting on a name in lookup.
- (b) A release, a queue's wake, or a signal of the waiter's task.
- (c) Made on the waiting thread before it looks. A wake that comes before the sleep ends that sleep at once.
- (d) Ruby for a Thread of its own, and the thread itself otherwise.

`Park.tla` checks the kept wake and the standing before the look, beside each one missing.

#### Thread Owners

Each thread sleeps as its owner has it sleep.

| Thread | Sleeps |
|---|---|
| a Ruby Thread | in a wait of Ruby's own |
| a Ruby Thread on Windows, or waiting for a lock under a Fiber scheduler | on its own, the GVL given up around it |
| a guest's | on its own |

A wait Ruby owns is Ruby's to schedule and to interrupt, so kobako asks Ruby for nothing while the Thread sleeps. Under a Fiber scheduler a lock wait keeps the whole Thread, as its Fibers outside any run are one task to a lock.

A run's caller waits on a pipe under a Fiber scheduler, which leaves the Thread to its other Fibers. One with no descriptor left for a pipe is refused, as its guest may wait for a run of another Fiber. `FiberWait.tla` checks the refusal, beside a caller that keeps the Thread and one that sleeps on a scheduler's only worker.

### Wait States

A wait has one of two states, as a Linux task's sleep has. The frontend picks the state by who can ask Ruby what woke the thread.

| Thread | State | When Ruby raises into it |
|---|---|---|
| a guest's | killable | its caller holds what Ruby raised, and interrupts the run |
| a Ruby Thread | interruptible | the wait ends, and the entry raises it |

An interruptible wait ends with ERESTARTSYS, which no guest sees. Ruby raises into its own wait as the Host App's mask allows, so an exception it defers stays deferred, as across a Ruby `Mutex`. What raises nothing, as `Thread#wakeup`, leaves the Thread asleep. `WaitSignal.tla` checks the entry's way beside two it replaced.

#### Linux Differences

The states are Linux's, and four points differ from it. Guest and Ruby threads share the vfs code, a thread outlives its run, and only the GVL tells Ruby's signals apart.

| Point | Linux | kobako |
|---|---|---|
| who picks the state | each call site | the frontend, for the thread |
| who restarts a call | the kernel, rewinding it | the entry, calling again |
| how long a fatal signal lasts | as its task does | until the outermost stretch ends |
| who finds a signal fatal | its sender, at once | the caller, holding the GVL |

### Request Futures

An exchange or a lookup is a future that only the guest waiting on it polls, under its `task_future`. The reactor never polls one; it only wakes the request's wait queue. So the guest cancels its own request, and no other thread holds the future meanwhile.

| When the guest polls | It holds |
|---|---|
| on each look, or a read that does not wait | the GVL, under `:hold` |
| while it sleeps | nothing of Ruby, inside the `Parker` |

| A request's future never | Since |
|---|---|
| calls Ruby (takes the GVL) | the GVL leads to it, so the group order would close a cycle |
| re-locks its own `task_future` | it would wait on itself |

`RequestPoll.tla` checks the guest's poll beside the reactor's wake.

## Group Obligations

A lock taken while another of the same kind is held is its group's obligation, since no edge between groups shows it. Each Context sets that order.

| Group | Obligation | Set in |
|---|---|---|
| vfs | ranks, ancestors first, addresses | [`filesystem/`](../filesystem/README.md#lock-order) |
| dcache | no rename lock taken inside a rename lock's write | [`filesystem/`](../filesystem/README.md#lock-order) |
| fsi | a Tmpfs directory before an entry it holds | [`filesystem/`](../filesystem/README.md#lock-order) |
| request | an exchange's future before its lookup's | [`network/`](../network/README.md#lock-order) |
| init | an initializer takes neither the GVL nor a sleeping lock | `GroupOrder.tla` |

## Host App Code

The Host App's own code is a lock group too, and the order holds only while it keeps to the rules in [Waits in Callbacks](../guides/concurrency.md#waits-in-callbacks).

```
Thread A         i_rwsem       Host Mutex       Thread B
   | holds          |              |               |
   |--------------->|              |               |
   |                |              | holds         |
   |                |              |<--------------|
   |                | waits        |               |
   |                |<-----------------------------|
   | callback waits |              |               |
   |------------------------------>|               |
```

`HostMutex.tla` reaches this deadlock, and `NestedRun.tla` the one two callbacks' runs reach through each other's Filesystems.

## Outside Systems

The order covers what kobako owns. Each system outside it meets the order at one place, and a model states what happens there.

| System | Meets kobako at | Modelled by |
|---|---|---|
| the Host App's code | a callback, or a lock held around a run | `HostMutex`, `NestedRun` |
| Ruby's own waits and interrupts | the GVL, and what Ruby raises into a wait | `VfsCallback`, `WaitSignal` |
| a Fiber scheduler | a caller's wait for its guest | `FiberWait` |
| Ruby's collector | a caller that never returns | `ForkGateCollectedEarly` |
| another process | a fork's copy of the memory | `ForkGate`, `ForkInherit` |
| the host's kernel | a socket, a file, a descriptor | none; taken to answer as documented |
| a network peer | a wait it may never answer | none; [the wait ends by itself](../network/README.md#body-write-ends) |

The models rest on one premise: what a process lends its runs serves that process alone. [Forked Resources](#forked-resources) keeps it across a fork.

## Lifecycles

The order keeps threads from waiting on each other; a lifecycle keeps every waiter woken. An owner that ends what a thread waits on must wake that thread, or the thread waits until its run's deadline. The rows below and in Abnormal Exits are rules; code that breaks one is a defect.

| Owner | Ends | Wakes its waiters by |
|---|---|---|
| a `RwSemaphoreGuard` | its hold | releasing on drop |
| a waiter leaving a `RwSemaphore`'s queue | its place | passing the handoff to whoever still waits, as `rwsem_del_waiter` |
| a walk holding a dentry in lookup | the lookup | `lookup_done` on drop, as Linux's `d_lookup_done` |
| a `SeqLock` write | the write | ending its count on drop, as `write_sequnlock` |
| the `Namespace` | every TCP socket left | aborting it, as `tcp_abort` |
| an exchange or a lookup | its future | cancelling it |
| the reactor | every socket, host pipe, and timer it watches | aborting each from a guard as its thread stops |
| a host pipe's read end the guest closes | its Windows thread's blocking read | cancelling the read, holding no lock, until the thread ends |

### Invocation Teardown

An Invocation ends what it holds as its Store drops, then the Frontend lets the run's Ruby objects go. Only the second order is load-bearing.

```
+------------------+
| Store drop (a)   |
+------------------+
         | then
         v
+------------------+
| Ruby pins (b)    |
+------------------+
```

- (a) Every open file, socket, exchange, and lookup goes, cancelling its future, and the `Namespace` aborts the TCP sockets left. Their order is free: only the guest polls a request, so nothing dials while the Store drops.
- (b) The Frontend holds the Ruby objects the run pinned until the Store is gone, so a Ruby Filesystem's `close` still reaches its Mount.

### Abnormal Exits

An owner must wake its waiters on every exit that runs code, a panic unwinding past it included. An exit that runs no code is kept away from a run instead.

| Exit | Runs drops | Rule |
|---|---|---|
| a panic unwinding | yes | the owner must wake its waiters from a guard's drop |
| a longjmp over Rust frames | no | Ruby runs only where no guest frame stands |
| a fork | no thread but the caller | a fork raises while any run is in progress, as [Fork Gate](#fork-gate) sets |
| a run's caller that never returns | no | collecting the caller ends its guest's waits |

No rule keeps a fork away from a background thread, the engine's own included. So a lock one takes after every run has ended is never one a forked child waits on, unless the forking thread holds it across the fork. A process-local value, such as the reactor or a count of connections or of runs waiting, holds the first way. The child puts a lock of its own in place and never takes the parent's. `CLOSE_ON_FORK` holds the second: `pthread_atfork` takes it before the fork and releases it in the parent and in the child, and a descriptor closes and loses its mark under it, so a fork finds each marked or closed.

#### Fork Gate

A fork through Ruby raises while any run is in progress, or one of the forking Thread's waits to start. So the child inherits no lock a run held, and no fork waits for a run. Otherwise the fork closes the gate in the same step, and opens it as it returns in the parent.

```
fork        prepare           runs
  |  (a)       |                |
  |----------->|                |
  |            |  raise or      |
  |            |  close (b)     |
  |            |      enter (c) |
  |            |<---------------|
  |<-----------|                |
  |  open (d)  |                |
  |----------->|--------------->|
```

- (a) `Process._fork` and `Process.daemon` reach the prepare; a fork(2) another C extension makes does not.
- (b) The check and the close are one step under `RUNS`.
- (c) A run that meets the gate closed waits outside it, holding no run and no GVL. An interrupt ends the wait.
- (d) Any return opens it, a raise included.

##### Gate Handover

The one wait left is a run entering while a fork is under way. These rules keep that wait finite.

| Rule | Keeps |
|---|---|
| the last fork to open enters every waiting run in that step | the next fork finds them in progress |
| a run is in progress until its guest ends | a collected caller's guest holds its locks until then |
| runs on one Fiber share its place, held until the last ends | a trap handler's run leaves the waiting one its place |
| a run starting under a waiting one never queues for a guest thread | the waiting one holds a thread, or is handed the next, until the handler returns |
| a run starting inside its own Thread's fork is refused | the fork goes on only once that run returns |
| a `_fork` hook inside the gate never waits for another Thread's run | that run waits on the gate; the Host App's boundary |
| the child opens nothing | its run registry is process-local |

`ForkGate.tla` checks the gate with each rule in place. `ForkGateWaits`, `ForkGateCheckApart`, and `ForkGateCollectedEarly` each take one rule away, and `ForkGateHookWaits` reaches the boundary. `ForkGateHandler.tla` checks one Fiber's place beside a trap handler, and a run inside the fork. Its five variants each take a rule away.

#### Forked Resources

A process lends its runs what it takes back: a guest thread, a pipe to wait on, a charge to a count. A forked child copies the holder but lent it nothing, so three rules keep the processes apart.

| Rule | Without it |
|---|---|
| only the process that lent a thing takes it back | the child's collector keeps its parent's pipe, or waits on its parent's queue |
| a run queued for a guest thread refuses its Thread a fork | another Fiber of the forking Thread waits in the child for a thread left behind |
| a run waiting for a fork refuses its Thread another | the run waits in the child for a fork left behind |

`Loan` in `kobako-runtime` keeps the first for everything lent. `ForkInherit.tla` checks all three. `ForkInheritTakesBack`, `ForkInheritQueued`, and `ForkInheritWaiting` each take one away.

#### Collected Callers

A run's caller never returns when its Fiber is left suspended in a callback or in a trap handler, or a longjmp passes over its frame.

| Step | What happens |
|---|---|
| nothing reaches the caller any more | the object it kept on its stack, `RunCaller`, goes too |
| the collector frees `RunCaller` | the pipe its caller slept on closes |
| it frees one before the guest started | its place at the gate, its count, and its guest thread are given back |
| it frees one whose guest runs | the guest is interrupted, and its calls into Ruby answer nothing, those standing included |
| the guest ends | its locks go, and the run is no longer in progress |

`RunCaller` marks the Ruby objects the run pinned rather than rooting them, so none of them keeps the Fiber alive.

## Models

The models check the group order and each edge's rule with TLC. A model of a broken rule must still deadlock or break its invariant, so each proves its rule holds the order up. Each `.cfg` opens with its expected outcome.

| Model | Checks | Expect |
|---|---|---|
| `GroupOrder` | no cycle; a run's own state and a task's state take nothing | ok |
| `VfsCallback` | vfs to ruby under release before wait | ok |
| `VfsCallbackHoldingGvl` | the same wait keeping the GVL | deadlock |
| `RequestPoll` | ruby to netg to request to sock, beside the reactor | ok |
| `HostMutex` | a callback waiting on a Host App Mutex | deadlock |
| `NestedRun` | a callback's run reaching back to another callback's Filesystem | deadlock |
| `Handoff` | a guest's thread served by its caller, with a nested run and an interrupt | ok |
| `HandoffThreadIdentity` | the same with each lock knowing its owner by thread | deadlock |
| `HandoffNoJoin` | the caller returning before its guest ends | deadlock |
| `HandoffScheduled` | a nested run on a Fiber a scheduler runs, left running | ok |
| `HandoffScheduledShared` | the same owning locks as the outer run | violated |
| `HandoffResumedScheduled` | a resumed nested run whose waits a scheduler takes | deadlock |
| `HandoffIdle` | an idle thread ending beside a run taking it | ok |
| `HandoffIdleUnlocked` | the same with the thread deciding apart from leaving the list | deadlock |
| `HandoffOrphaned` | a guest's calls standing one in another as its caller goes for good | ok |
| `HandoffOrphanedOneAnswer` | the same with only the innermost call ending | deadlock |
| `ForkGate` | a fork beside runs that wait, nest, join it, or are collected | ok |
| `ForkGateWaits` | the same with the fork waiting for the runs | deadlock |
| `ForkGateCheckApart` | the same with the check and the close apart | deadlock |
| `ForkGateCollectedEarly` | a collected run counted out before its guest ends | deadlock |
| `ForkGateHookWaits` | a `_fork` hook inside the gate waiting for a run | deadlock |
| `ForkGateHandler` | a trap handler running or leaving, as its Fiber's run waits | ok |
| `ForkGateHandlerOnePlace` | the same with the first run to end taking the Fiber's place | deadlock |
| `ForkGateHandlerQueues` | the same with the handler's run queueing for a guest thread | deadlock |
| `ForkGateHandlerQueuesBehind` | the same with it queueing behind a queued run alone | deadlock |
| `ForkGateHandlerKeeps` | the same with a collected run keeping its place | violated |
| `ForkGateHandlerWaitsInside` | the same with a run inside the fork waiting for it | deadlock |
| `ForkInherit` | a child's copy of what its parent lent a run | ok |
| `ForkInheritTakesBack` | the same with a process taking back what another lent | violated |
| `ForkInheritQueued` | the same with a fork beside its own Thread's queued run | violated |
| `ForkInheritWaiting` | the same with a fork beside its own Thread's run waiting for one | violated |
| `WaitSignal` | a Ruby Thread woken as it waits, asked at its entry | ok |
| `WaitSignalInterrupt` | the same with nobody making the call again | violated |
| `WaitSignalInPlace` | the same asked inside the wait | violated |
| `Park` | a waiter sleeping through its parker, beside a waker and a signal | ok |
| `ParkLostWake` | the same with a wake reaching only a thread asleep | deadlock |
| `ParkStandsLate` | the same with the waiter standing after its look | deadlock |
| `FiberWait` | two Fibers' callers on one Thread, one refused with no pipe left | ok |
| `FiberWaitKeepsThread` | the same with that caller sleeping the whole Thread | deadlock |
| `FiberWaitOneWorker` | the same with both sleeping on a scheduler's one worker | deadlock |

`Locks.tla` is the thread model each edge's model builds on; `Handoff.tla` and `HandoffOrphaned.tla` stand apart, as they model one run's two threads. `ForkGate.tla`, `ForkGateHandler.tla`, and `ForkInherit.tla` stand apart too, as they model runs rather than locks, `WaitSignal.tla` as it models one Thread's calls, `Park.tla` as it models one wait, and `FiberWait.tla` as it models one Thread's Fibers.

### Model Checks

A change to a lock, an edge, or a rule runs the models again.

1. Download `tla2tools.jar` from the TLA+ tools release.
2. Set `TLA2TOOLS_JAR` to its path.
3. Run `bundle exec rake locking:check`.

A new edge goes into `GroupOrder.tla` first. A new rule gets a model where it holds and one where it breaks. Each model keeps to two threads and a few locks, so the whole check runs in seconds. A rule that needs more states is a design grown too complex.
