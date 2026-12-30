# Locking

This document is for whoever adds a lock or a wait. It holds the order of all locks, and the deadlocks that order prevents.

How runs share a process is in [`resources/`](../resources/README.md). What a Host App must avoid is in the [concurrency guide](../guides/concurrency.md#avoid-stuck-waits).

## The Problem

A run takes locks in Rust, and in the middle it may call Ruby. Ruby has a lock of its own, the GVL, which every Ruby `Thread` needs. So two runs can each hold what the other waits for:

```
Thread A                          Thread B
holds a directory's lock          holds the GVL
its callback needs the GVL        needs the directory's lock
        └──────── each waits for the other ────────┘
```

No timeout is a fix, since a Host App may set none. The order below makes the case impossible instead.

## Lock Order

Every lock is in one of three tiers. A thread holding one waits only for a lower one.

```
┌────────────────┐
│ sleeping locks │  a directory's lock, a rename, a copy-up, a lookup
└───────┬────────┘
        │ a callback takes
        ▼
┌────────────────┐
│ GVL            │  Ruby's own
└───────┬────────┘
        │ holds briefly
        ▼
┌────────────────┐
│ other locks    │  everything else
└────────────────┘
```

A sleeping lock may be held while Ruby runs, since a Ruby filesystem answers under it. A lock in the last tier may not.

## Lock Rules

Breaking one of these brings back a deadlock.

1. Give up the GVL before sleeping. Above, Thread B then lets Thread A go on. The `Parker` the Ruby gem registers does it for every sleep.
2. Never call Ruby or sleep under a lock of the last tier.
3. A request's future never calls Ruby. The guest may poll it while holding the GVL.
4. A lock belongs to a run, not to a thread. A run nested in a callback works for its outer run. Asking for that run's lock is granted or refused at once, never waited for.
5. Use the same rules in both `gvl:` modes. Under `:hold` runs overlap less, so a mistake shows less often, not never.

## Lock Groups

Locks that work together form a group. Each group is checked alone, and only the edges between groups are checked together.

```
┌───────────────┐ callback ┌──────┐  holds  ┌─────────────┐
│ filesystem    │─────────▶│ GVL  │────────▶│ network     │
└───────┬───────┘          └──────┘         └──────┬──────┘
        │ holds                                    │ polls
        ▼                                          ▼
┌───────────────┐                           ┌─────────────┐
│ dentry cache  │                           │ request     │
└───────────────┘                           └──────┬──────┘
                                                   │ drives
                                                   ▼
                                            ┌─────────────┐
                                            │ socket      │
                                            └─────────────┘
```

An arrow means "takes the lower while holding the upper". Every lock and edge is listed in [`GroupOrder.tla`](tla/GroupOrder.tla), where a new one goes first.

The order inside a group is set by the [filesystem](../filesystem/README.md#lock-order) and the [network](../network/README.md#lock-order). A lock used by one type alone keeps its rule in that type's comment.

## Wake Rules

The order keeps threads from waiting on each other. These keep a waiting thread from sleeping for ever.

1. Stand in line first, then look, then sleep. A waiter that looks first can miss a wake that comes between the two.
2. Who ends something wakes all who wait on it. That includes a lock's holder, a socket, a lookup, and the reactor itself.
3. Do it from a guard's drop, so a panic wakes them too.
4. Never let Ruby jump over a Rust frame. A `longjmp` runs no drop, so Ruby runs only where no guest frame stands.
5. Look and leave in one step. An idle guest thread about to end checks under the list's lock that no run has just taken it. Otherwise that run waits for a thread that is gone.

## Fork Rules

A forked child has only the thread that forked. A lock any other thread held stays locked there for ever.

1. A fork raises while a run is in progress, and otherwise closes a gate that keeps new runs out. The check and the close are one step.
2. The fork that opens the gate lets every waiting run in, in that same step. Woken only, they could lose to the next fork every time.
3. The child replaces what its parent's threads used, such as the reactor. It never takes the parent's lock.
4. Only the process that lent a thing takes it back. Otherwise the child's collector would wait on its parent's queue.

A fork that a C extension makes by itself does not pass the gate.

## Abandoned Runs

A service may suspend the run's Fiber, and nothing may resume it. The run then holds its locks with no caller to finish it. Ruby's collector ends it instead:

1. The Fiber is collected. The run only marks its Ruby objects, since rooting one would keep the Fiber alive.
2. The guest is interrupted.
3. The guest ends, and its locks go.

Any run lets go of its Ruby objects only after its Wasm store is dropped. A Ruby filesystem's `close` must still reach its mount.

## Host App Code

The order holds only for kobako's own locks. A Host App can still close a cycle in two ways, and the models show both:

| The Host App | Model |
|---|---|
| holds a `Mutex` around a run, and takes it in a callback too | `HostMutex` |
| starts a run in a callback that reaches another callback's filesystem | `NestedRun` |

## Models

TLA+ models in [`tla/`](tla/) check these rules, and each file opens with what it checks. A variant takes one rule away and must fail, which shows the rule is needed.

| To change | See |
|---|---|
| any lock or edge | `GroupOrder` |
| how a thread sleeps or is woken | `Park`, `WaitSignal`, `FiberWait` |
| what holds the GVL as it waits | `VfsCallback`, `RequestPoll` |
| a guest's thread and its caller | `Handoff`, `HandoffIdle`, `HandoffOrphaned` |
| a fork | `ForkGate`, `ForkGateHandler`, `ForkInherit` |

### Model Checks

Run the models after changing a lock, an edge, or a rule.

1. Put a new edge in `GroupOrder.tla`. Give a new rule one model where it holds, and one where it is taken away.
2. Set `TLA2TOOLS_JAR` to the path of `tla2tools.jar`, from the TLA+ tools release.
3. Run `bundle exec rake locking:check`.

Keep each model to two threads and a few locks, so the whole check takes seconds. A rule that needs more means the design has grown too complex.

## References

When the rules above leave a question open, answer it as the reference for that part does.

| Question | Follow |
|---|---|
| a sleeping lock, and how a wait ends | Linux's `rwsem` and task states |
| the order of filesystem locks | Linux's `directory-locking.rst` |
| who owns a lock across Fibers, and what may interrupt a wait | CRuby's `Mutex` |

One difference from Linux matters. Linux restarts an interrupted call by itself. In kobako only the GVL's holder can ask Ruby what woke it. So the call goes back to its entry, which asks and then calls again.

## Code Map

Each file's own comment says how it works.

| To change | Start at |
|---|---|
| sleeping locks | `crates/kobako-runtime/src/locking.rs` |
| waiting and waking | `crates/kobako-runtime/src/sched.rs`, `crates/kobako-runtime/src/wait.rs` |
| how a Ruby `Thread` sleeps | `ext/kobako/src/park.rs`, `ext/kobako/src/gvl.rs` |
| runs in progress, and the gate | `ext/kobako/src/run.rs` |
| guest threads | `ext/kobako/src/handoff.rs`, `ext/kobako/src/caller.rs` |
| what a forked child replaces | `crates/kobako-runtime/src/fork.rs`, `ext/kobako/src/fork.rs` |
