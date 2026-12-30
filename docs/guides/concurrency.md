# Concurrency

A sandbox keeps no state from any run, so `Thread`s may share one sandbox or use
their own. Each invocation owns its handles, captures, and usage either way.

```
Thread A --eval--> +---------+ --> Execution A
                   | Sandbox |
Thread B --eval--> +---------+ --> Execution B
```

A `Fiber` runs one invocation at a time. Each guest runs on a thread kobako keeps.
So a `Fiber` suspended inside a service leaves its `Thread` free for another
`Fiber`'s run, and the two end in either order.

## Shared Setup

Sharing a sandbox makes its setup a template every invocation starts from.

| What you set up | Who reaches it | What it owes |
|---|---|---|
| `bind`, `mount`, `egress` on the sandbox | every `Thread` sharing the sandbox | thread safety; only what every request may reach |
| `ctx.bind`, `ctx.mount`, `ctx.egress`, or an extension `provider:` | that invocation alone | nothing |

Keep the template minimal and give each request the rest through its
`Context`. A `Context` may grant more than the sandbox does, but only at a path
or name the sandbox declared.

```ruby
sandbox = Kobako::Sandbox.new.mount("/data", Kobako::Filesystem::Tmpfs.new)
sandbox.eval(script) { |ctx| ctx.mount("/data", tenant_files, access: :read_write) }
```

Choosing per invocation keeps concurrent requests apart, such as one
tenant's files or user from another's.

## Run Count

A process runs as many invocations at once as `Kobako.max_guest_threads`, and a
run past them waits its turn. It is one for each CPU the process may use, and
never fewer than two, until you set another.

```ruby
Kobako.max_guest_threads        # => 16
Kobako.max_guest_threads = 64
```

Raising it starts the waiting runs at once. Lowering it ends no run: the next
one waits, and the threads past it end once idle. It is the process's, shared
by every sandbox.

| A run started | While every guest thread carries a run |
|---|---|
| by a `Thread` running nothing else | waits, as for a Ruby `Mutex` |
| on a `Fiber` under a `Fiber` scheduler, with either `gvl:` | waits, as the `Thread`'s other `Fiber`s run |
| inside a service or a mount's block | raises `Kobako::TrapError` |
| in a trap handler, while the run it interrupts waits | raises `Kobako::TrapError` |
| on another `Fiber` of a `Thread` with no scheduler | raises `Kobako::TrapError` |
| on another `Fiber`, on Windows, under a scheduler without `blocking_operation_wait` | raises `Kobako::TrapError` |

Windows has no wait such a scheduler can take. A `Fiber` waiting there would
keep the `Thread`'s other `Fiber`s from ending their runs.

A run's `timeout` counts from its guest's start, so the wait is no part of it.
An interrupt ends the wait, and `Sandbox#stat(:waiting_runs)` counts it.

### Process Waiters

`#open` starts its run on a `Thread` of its own, the waiter it returns.

| Concern | The waiter's run |
|---|---|
| run count | counts as any other run |
| `waiter.raise` | interrupts it, as § Interrupts says |
| a failure | raises from `waiter.join` and `waiter.value` alone, even under `Thread.abort_on_exception` |
| a wait on a pipe | an `:io` delay, counted in `:waiting_runs`, as a socket's |

### Held Threads

A run keeps its guest thread until it ends, whatever it waits on meanwhile.

| A run that | Keeps other runs waiting |
|---|---|
| waits in a service, as on a remote API | for as long as the service takes |
| never ends, with `timeout: nil` | for good, once as many as the guest threads |
| starts another run in a callback | while that run is refused or runs |
| is on a suspended `Fiber` whose `Thread` ended | until another run finds no thread free |
| is on a suspended `Fiber` you dropped, its `Thread` living | until Ruby collects it, which may be never in an idle process |

kobako never has Ruby collect garbage to free a thread, as that stops every
`Thread` of the process. So finish a `Fiber` you suspend in a run rather than
drop it.

The run a callback starts under keeps its thread until the callback returns.
So waiting there would never end, and the nested run raises instead. A limit
below two is refused, as one run and its nested run need a thread each.

A trap handler or a finalizer can land while a run's guest computes. A run it
starts on that `Fiber` raises `Kobako::TrapError`: no callback holds the guest,
so the new run has nothing to nest in.

### Limit Size

Set the limit to the runs your host app keeps going at once, nested ones
counted. That is the runs it starts each second, times the seconds each takes,
waits in services included.

| Runs each second | Each takes | Limit |
|---|---|---|
| 50 | 10 ms, computing | the default |
| 50 | 2 seconds, calling a remote API | at least 100 |

Past the number of CPUs, runs that compute slow each other down.

### Host Limits

A run also takes address space from the process, and the first on a guest
thread starts that thread. One the process has no room for raises at once.

| Out of | Raises |
|---|---|
| threads, building the first sandbox | `Kobako::SetupError` |
| threads, starting a run | `Kobako::TrapError` |
| address space, starting a run | `Kobako::TrapError` |
| descriptors, starting a run under a `Fiber` scheduler | `Kobako::TrapError` |

The next run goes on once room is free. The process holds your own `Thread`s and
the guest threads together. On Ruby 3.3, a refused `Thread.new` hangs the whole
process (Ruby Bug #20779). So keep your `Thread`s below that limit, or move to
Ruby 3.4.

## GVL Modes

By default an invocation holds Ruby's GVL while its guest runs. It hands the GVL
to a waiting `Thread` each quantum, as Ruby's own `Thread`s do. The quantum is
100 ms, or `RUBY_THREAD_TIMESLICE` on Ruby 3.4 and later. Set that before Ruby
starts, as Ruby reads it then and kobako as it loads. A guest goes on while
another `Thread` holds the GVL. So a long run under `:hold` may overlap others
and use more than one core. Each wait on the host gives the GVL up in either mode,
so a sleeping guest never stalls other `Thread`s. `gvl: :release`
drops the GVL while the guest runs and takes it back for each service call.

```ruby
sandbox = Kobako::Sandbox.new(gvl: :release)
```

| Mode | Throughput | Pays |
|---|---|---|
| `:hold` (default) | runs at once take as long as one by one, at any `Thread` count | a long run waits for its turn at the GVL |
| `:release` | scales compute-bound scripts with `Thread`s, about 8× on 16 cores | a handoff at every service call |

The mode is fixed per sandbox. Isolation, handles, captures, and outcomes stay
the same. Dispatch-heavy scripts match or trail `:hold` under `:release`;
`rake bench:row[id]` with the `headline/h3-parallel-*` rows measures both on
your hardware.

### Interrupts

A run takes what Ruby delivers while the guest runs, within a quantum under
`:hold`, and stops the guest at what raises. A callback takes interrupts as the
host app's own mask allows.

| Arrives | In either mode |
|---|---|
| while the guest runs, as a raising `trap` block does | the guest stops, and the run raises it; no callback sees it |
| while a service or a mount's block runs | that callback takes it, as its mask allows |

A run waiting on the host goes on through a `Thread#wakeup` or a
trap that raises nothing. A wakeup that raises ends the run's waits, and the run
raises it once it ends.

A `Thread` of your own may wait for a lock too, as `Overlay.new` waits for a
`Tmpfs` a run writes. It waits as it would for a Ruby `Mutex`. What raises is
raised by that call, and an exception your `Thread.handle_interrupt` defers
stays deferred.

### M:N Scheduler

Ruby's M:N scheduler (`RUBY_MN_THREADS=1`) may move a `Thread` between native
threads. A run follows its `Thread` wherever Ruby moves it. A `Thread` waiting
for its guest or for a lock waits in a wait of Ruby's own.

The scheduler itself fails some processes, with or without kobako loaded.
kobako adds no failure of its own and keeps no `Thread` off the scheduler.

| Ruby | The scheduler's own failure |
|---|---|
| 3.3 | a crash as a `Thread` starts, seen rarely |
| 3.4 | a crash or a process stopped for good, seen rarely |
| 4.0.0 to 4.0.10 | a crash as the process ends |
| 4.1.0 | none seen |

On Ruby 4.0 the crash comes after every run answered. A process that ends
through `exit!` showed none.

## Fiber Schedulers

Each guest runs on a thread kobako keeps, so `Fiber`s of one `Thread` overlap their
runs where a `Fiber` scheduler can switch them.

| While a run | Other `Fiber`s of the `Thread` |
|---|---|
| is in a service doing scheduler-aware I/O | run |
| waits on a guest releasing the GVL, off Windows | run |
| waits on a guest releasing the GVL, on Windows, under a scheduler with `blocking_operation_wait` | run |
| waits on a guest releasing the GVL, on Windows, under another scheduler | wait, until the run ends |
| waits on a guest keeping the GVL | wait, until the run ends |

A run waits for its guest in a wait of Ruby's own, which Ruby hands to any
scheduler. A scheduler stopping the waiting `Fiber` ends the run, which raises
what the scheduler raised.

### Waiting Fibers

Off Windows, each run a `Fiber` waits on holds two descriptors, queued for a guest
thread or on its guest. A process out of them refuses the next run, as § Host
Limits says. A semaphore keeps the `Fiber`s past its limit waiting with none:

```ruby
limit = Async::Semaphore.new(Kobako.max_guest_threads * 4)
Sync do |task|
  scripts.each { |script| task.async { limit.acquire { sandbox.eval(script) } } }
end
```

| Semaphore's limit | Effect |
|---|---|
| below the guest threads | some stay idle, so throughput falls |
| from the guest threads up | throughput stays as without one |
| past half the free descriptors | runs may be refused |

Acquire it around the outermost run alone. A run nested in a callback would wait
for a place its outer run keeps.

### Awaited Tasks

A service that awaits another task's run keeps its own guest thread meanwhile.
Once such services hold every guest thread, the runs they await never start.

| A service that | Under every guest thread held |
|---|---|
| starts a run itself | raises `Kobako::TrapError` at once |
| awaits a run another task or `Thread` starts | waits for good, until something interrupts it |

kobako cannot see what a service awaits, and `timeout` ends no wait of a
service's own. So give that wait a deadline, or bound the outer runs below
`Kobako.max_guest_threads` with a semaphore.

## Waits in Callbacks

A Ruby filesystem's callback, or a mount's block, runs while the run holds
that filesystem's directory lock. Waiting there on another `Thread` that may
reach the same filesystem deadlocks both.

The lock is shared only where the filesystem is. One mounted directly is built
afresh for each run, so no other `Thread` reaches its lock. One stacked as an
overlay's layer is built once with the overlay and shared by every run.

| In a callback | Effect |
|---|---|
| a `Mutex` another `Thread` holds while it runs a sandbox on the filesystem | both `Thread`s wait |
| `Thread#join` or `Queue#pop` on such a `Thread` | the same |
| a run whose mounts lead back to this filesystem's callbacks | two such runs may wait on each other |
| a run on another `Fiber` of this `Thread` | as [Other Fibers](#other-fibers) sets |
| work on the calling `Thread` alone | safe |

Either side ends such a wait: the waiting run at its `timeout`, or an interrupt
of either `Thread`. The callback's own wait never ends alone.

### Other Fibers

A run a callback starts on another `Fiber` of its `Thread` holds locks as the
callback's run. CRuby refuses a `Mutex` another `Fiber` of the `Thread` owns the same
way. Where a `Fiber` scheduler takes the run's waits, the run holds locks of its
own, as CRuby leaves a `Mutex` wait to the scheduler.

| The `Fiber`, reaching this filesystem | Effect |
|---|---|
| an `Enumerator`, or any `Fiber` with no such scheduler | refused at once as a deadlock |
| one the scheduler runs, left running | waits until the callback returns |
| one the scheduler runs, resumed and waited on | waits, until its `timeout` |

The scheduler cannot switch back to the `Fiber` that resumed the waiting one. So
neither goes on until the run's `timeout`.

### Wait Conditions

Two `Thread`s wait on each other only while all four hold. Taking any one away
lets both finish.

| Condition | Taken away by |
|---|---|
| the runs share one filesystem instance | each run mounting its own |
| the callback waits as it changes a directory | a callback that never waits |
| a `Thread` runs a sandbox holding what the callback waits for | holding nothing, or every run taking it first |
| that run reaches the directory being changed | a sibling or parent directory |

A Ruby filesystem's callback runs under the lock even to look a name up, so
there the second condition is wider.

### Safe Callbacks

Each way takes one condition, or its wait, away.

| Way | Cost |
|---|---|
| run no sandbox while holding a lock the callback takes | the host app shapes its own critical section |
| give the callback's wait a deadline of its own | that change is refused once it passes |

## Forking

A forked child keeps only the `Thread` that forked, so a lock a run held would
stay held in the child. Once a sandbox is built, every fork through Ruby
raises while any run is in progress. `Kernel#fork`, `IO.popen("-")`, and
`Process.daemon` are all checked.

| Fork | Outcome |
|---|---|
| while no run is in progress, as a preloading server does | forks at once |
| while a run on any `Thread` is in progress | raises `RuntimeError`; fork again once it ends |
| while a run of the same `Thread` waits for a guest thread or a fork | the same |
| on macOS, after a guest's HTTPS | raises `RuntimeError` naming that server |

A run is in progress until its guest ends, its caller collected or not. The
refusals raise `RuntimeError`, not a `Kobako::Error`. A `rescue` for a
failed run never catches one by mistake.

macOS verifies a certificate through system services whose threads a child
does not inherit. A child that touches them crashes. So a preloading server
forks before any guest makes an HTTPS request. Under Pitchfork, kobako calls
`Pitchfork::Info.no_longer_fork_safe!` once the first such run ends, and
Pitchfork forks from another worker.

### Runs During Forks

A fork under way holds new runs back until it returns.

| A run started meanwhile | Outcome |
|---|---|
| on another `Thread` | waits for the fork |
| on another `Fiber` a scheduler runs | the same |
| on the forking `Thread`, by a trap handler, a finalizer, or a `_fork` hook | raises `Kobako::TrapError`, as the fork waits for it |

### Fork Hooks

A fork can still meet a wait, or skip the check, in these places.

| Watch for | Because |
|---|---|
| a `fork(2)` another C extension makes | it skips the check; make it while no run is in progress |
| a `_fork` hook prepended after the first sandbox that stops a service | it runs before the check; restart the service in `ensure` |
| a `_fork` hook prepended before the first sandbox that awaits another `Thread`'s run | that run waits for the fork, which waits for it |
| a trap handler on the forking `Thread` that awaits another `Thread`'s run | the same |
| a `Fiber` left suspended in a run | every fork raises until the `Fiber` is collected and its guest ends |
| `Thread`s forking so often their forks always overlap | a starting run waits until they stop |

## Rust SDK

An `Arc<Sandbox>` serves concurrent `&self` invocations from many threads. The
SDK has no GVL; the borrow checker proves the shared setup is only
read.

```rust
let sandbox = Arc::new(sandbox);
let handles: Vec<_> = (0..4)
    .map(|_| {
        let sandbox = Arc::clone(&sandbox);
        thread::spawn(move || sandbox.eval("1 + 1"))
    })
    .collect();
```

A bound `Receiver` is `Send + Sync`, so the type system asks for the thread
safety that Ruby leaves to you.

### Forked Children

On macOS the bundled engine takes a guest's faults over a Mach port by
default, and a forked child cannot run a sandbox. A host that forks and runs
sandboxes in the child turns on the `posix-signals-on-macos` feature. The Ruby
gem always has it on.

| Feature | Forked child | A Mach port crash reporter |
|---|---|---|
| off, the default | cannot run a sandbox | sees the guest's faults apart |
| on | runs sandboxes as usual | takes the guest's faults as crashes |

The choice holds for the whole process. A wasmtime engine the host builds
itself must make the same one, or building it panics.

The SDK does not check a fork, as the Ruby gem does. A Rust host forks only
while no run is in progress. On macOS it forks before any guest makes an
HTTPS request.
