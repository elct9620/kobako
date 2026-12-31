# Resources

This document is for whoever changes what a run holds or waits for. It holds the decisions the code cannot show.

The order of single locks is in [`locking/`](../locking/README.md). What a Host App sets is in the [concurrency guide](../guides/concurrency.md).

## The Problem

Many runs share one process: its threads, its sockets, Ruby's GVL, and its memory. One requirement decides everything here:

> What one run occupies never jams another. A run may be slow, but it never waits for ever.

| kobako promises | It does not promise |
|---|---|
| each run gets its chance to finish | equal shares, priorities, or weights |
| a run's limits hold whatever others do | that a run is as fast as when alone |

kobako bounds each run alone. What all of them use together is the Host App's to size.

## Wait Order

Everything a run can wait for sits in one of six tiers. A run holding one waits only for a tier below it, so no two runs can wait for each other.

```
┌────────────────┐
│ guest threads  │  held for a run
└───────┬────────┘
        ▼
┌────────────────┐
│ fork gate      │  held for one fork
└───────┬────────┘
        ▼
┌────────────────┐
│ sleeping locks │  held for one filesystem operation
└───────┬────────┘
        ▼
┌────────────────┐
│ reactor        │  held for one turn
└───────┬────────┘
        ▼
┌────────────────┐
│ GVL            │  held for one quantum
└───────┬────────┘
        ▼
┌────────────────┐
│ other locks    │  held for a moment
└────────────────┘
```

Sleeping locks stand above the reactor because a callback under a directory lock may start a run that uses the network.

## Tier Rules

Each tier owes the others three promises. A change inside a tier is safe while it still keeps them, whatever the other tiers do.

| Promise | Means |
|---|---|
| lock ordering | who holds it waits only for a lower tier |
| starvation freedom | who waits for it gets it |
| forward progress | who holds it lets go |

The same few rules keep them in every tier:

1. Hand it over, never only wake. A freed thread, lock, or gate goes to the first in line in the same step. A woken waiter could lose it to a newcomer every time.
2. Bound the work done while holding it. The reactor gives each socket a bounded share of a turn, and a long filesystem loop has points where it can stop.
3. Never need the guest's help to let go. An untrusted guest may loop for ever, so the caller gives up the GVL by itself each quantum.
4. Give up the GVL before any wait.
5. Never count on a timeout. A Host App may set none, so a rule must hold without one.

## Guest Threads

A run takes one of a fixed number of threads before all else, and one past them queues. Three cases would jam that queue:

1. A run nested in a callback raises when no thread is free. Its outer run keeps a thread until it returns, so waiting could wait for itself.
2. A run whose Ruby `Thread` ended is ended by the next run that finds no thread free. Nothing will ever resume its Fiber.
3. A run started while the process exits raises rather than wait for the main `Thread`'s Fibers. They go on only after every other `Thread` ended.

A Fiber dropped on a living `Thread` keeps its thread until Ruby collects it. kobako never asks for that collection. It stops every `Thread`, and a busy process would ask again for each run that waits.

## Memory Rules

A run is treated as a small virtual machine. `memory_limit` is the guest's RAM, and what kobako spends to serve it is overhead.

1. Nothing waits for memory. A growth past the limit fails at once, and the script may free something and try again.
2. Overhead is not charged as it is spent. Each part is instead a count some limit already sets, times a fixed size. A new kind of overhead owes both.
3. A shared object is charged to no run. Otherwise one run could make another pay.

| Overhead | Is counted by |
|---|---|
| sockets, lookups, TLS sessions | `open_connection_limit` |
| listings, request bodies, response heads | `open_file_limit` |
| what one call carries | `memory_limit`, and 16 MiB for a message |
| a sampled run's trace | a fixed number of events for each span name |
| connections still sending after their run | 64 for the process, each for a fixed time |

Linux lets that last kind stay for as long as its peer responds. Here a peer could keep a place by taking a byte at a time, so fairness decides instead.

## Host App Code

The Host App's own code is outside these rules, because kobako cannot make it return. Each of these can jam runs, and is the Host App's to avoid:

| The Host App | Then |
|---|---|
| holds a lock around a run whose callback needs it | the run and the lock's owner wait for each other |
| has a callback that never returns | that run keeps its thread |
| sets no timeout on a script that never ends | that run keeps its thread |
| lets forks overlap without end | no run gets past the gate |

## Models

TLA+ models in [`tla/`](tla/) check these rules. A rule belongs in a model only when removing it would jam another run. Whether a number is right is a test's to show.

| Model | Checks |
|---|---|
| `ResourceOrder` | the order of the tiers |
| `GuestThreads`, `SleepingLocks`, `Reactor`, `Gvl`, `OtherLocks` | the promises of one tier |
| `Assembly` | that the promises are enough together |

The fork gate's models are locking's. Each `.cfg` with a suffix takes one rule away, and must fail. That shows the rule is needed.

### Model Checks

Run the models after changing a tier, its order, or a promise.

1. Put a new edge in `ResourceOrder.tla`, or a new rule in its tier's model with a `.cfg` that removes it.
2. Set `TLA2TOOLS_JAR` to the path of `tla2tools.jar`.
3. Run `bundle exec rake resources:check`.
4. If a lock's order changed, run `bundle exec rake locking:check`.

The suite must end within thirty seconds. A rule that needs longer means the design has grown too complex.

## References

When the rules above leave a question open, answer it as the reference for that part does. Where Linux and fairness between runs disagree, fairness wins.

| Question | Follow |
|---|---|
| what counts as the guest's memory, and what as overhead | gVisor and Firecracker |
| a refused growth | Linux's memory cgroup |
| handing a sleeping lock over | Linux's `rwsem` |
| when a caller gives up the GVL | CRuby's timer |

## Code Map

Each file's own comment says how it works.

| To change | Start at |
|---|---|
| guest threads and their queue | `ext/kobako/src/handoff.rs`, `ext/kobako/src/run.rs` |
| what a caller does while its guest runs | `ext/kobako/src/caller.rs` |
| sleeping locks | `crates/kobako-runtime/src/locking.rs` |
| the reactor's turn | `crates/kobako-runtime/src/reactor.rs` |
| connection counts | `crates/kobako-runtime/src/net/connections.rs` |
| the guest's memory | `crates/kobako-runtime/src/memcg.rs`, `crates/kobako-wasmtime/src/limiter.rs` |
