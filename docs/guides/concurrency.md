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

The number is the process's, shared by every sandbox. Raising it starts the
waiting runs at once, and lowering it ends no run. One below two raises
`ArgumentError`. A run `#open` starts counts as any other.

| A run started | While every guest thread carries a run |
|---|---|
| by a `Thread` running nothing else | waits its turn |
| on a `Fiber` under a `Fiber` scheduler | waits, as the `Thread`'s other `Fiber`s run |
| inside a service or a mount's block | raises `Kobako::TrapError` |
| in a trap handler, while the run it interrupts waits | raises `Kobako::TrapError` |
| on another `Fiber` of a `Thread` with no scheduler | raises `Kobako::TrapError` |

A trap handler or a finalizer may land while a guest computes. A run it starts
there raises `Kobako::TrapError`, even with a guest thread free.

The wait is no part of the run's `timeout`. An interrupt ends it, and
`Sandbox#stat(:waiting_runs)` counts it.

### Held Threads

A run keeps its guest thread until it ends, whatever it waits on meanwhile.

| A run that | Keeps other runs waiting |
|---|---|
| waits in a service, as on a remote API | for as long as the service takes |
| never ends, with `timeout: nil` | for good, once as many as the guest threads |
| starts another run in a callback | while that run goes on |
| is left on a suspended `Fiber` | until you resume it to its end, or Ruby collects it |

Ruby may never collect a `Fiber` in an idle process. So resume each one you
suspend in a run until the run ends.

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

A run the process has no room for raises at once, and the next goes on once
room is free.

| Out of | Raises |
|---|---|
| threads, building the first sandbox | `Kobako::SetupError` |
| threads, starting a run | `Kobako::TrapError` |
| address space, starting a run | `Kobako::TrapError` |
| descriptors, starting a run under a `Fiber` scheduler | `Kobako::TrapError` |

Your own `Thread`s and the guest threads share the process's limit. On Ruby 3.3,
a `Thread.new` past it hangs the whole process (Ruby Bug #20779). Stay below the
limit there, or move to Ruby 3.4.

## GVL Modes

`gvl:` says whether a guest keeps Ruby's GVL as it computes. It is fixed per
sandbox, and changes nothing else about a run.

```ruby
sandbox = Kobako::Sandbox.new(gvl: :release)
```

| Mode | Suits | Pays |
|---|---|---|
| `:hold` (default) | scripts that mostly call services | runs that compute take turns, as Ruby's own `Thread`s do |
| `:release` | scripts that mostly compute, each on a core of its own | a handoff at every service call |

Under `:hold` a guest hands the GVL to a waiting `Thread` every 100 ms. On Ruby
3.4 and later, `RUBY_THREAD_TIMESLICE` sets another time, read as Ruby starts.
In either mode, a guest that waits on the host gives the GVL up.

### Interrupts

A `Thread#raise`, a `Thread#kill`, or a `trap` block that raises ends a run.

| Arrives | In either mode |
|---|---|
| while the guest runs | the guest stops, and the run raises it; no callback sees it |
| while a service or a mount's block runs | that callback takes it, as its `Thread.handle_interrupt` mask allows |

To stop a run `#open` started, raise into its waiter.

### M:N Scheduler

kobako runs under Ruby's M:N scheduler (`RUBY_MN_THREADS=1`). The scheduler
itself fails on some Rubies, with or without kobako.

| Ruby | The scheduler's own failure |
|---|---|
| 3.3 and 3.4 | a rare crash; on 3.4 a rare hang too |
| 4.0.0 to 4.0.10 | a crash as the process ends, unless through `exit!` |
| 4.1.0 | none known |

## Fiber Schedulers

`Fiber`s of one `Thread` overlap their runs where a `Fiber` scheduler can switch
them.

| While a run | Other `Fiber`s of the `Thread` |
|---|---|
| is in a service doing scheduler-aware I/O | run |
| waits on a guest under `gvl: :release` | run |
| waits on a guest under `gvl: :hold` | wait, until the run ends |

A scheduler stopping the waiting `Fiber` ends the run, which raises what the
scheduler raised.

On Windows, use a scheduler with `blocking_operation_wait`. Without it, the other
`Fiber`s wait under `gvl: :release` too. A run on another `Fiber` then raises
`Kobako::TrapError` while every guest thread carries a run.

### Waiting Fibers

Off Windows, each run a `Fiber` waits on holds two descriptors, and a process out
of them refuses the next run. A semaphore keeps the `Fiber`s past its limit
waiting with none:

```ruby
limit = Async::Semaphore.new(Kobako.max_guest_threads * 4)
Sync do |task|
  scripts.each { |script| task.async { limit.acquire { sandbox.eval(script) } } }
end
```

Keep its limit between the guest threads and half the free descriptors. Acquire
it around the outermost run alone, as a nested run would wait for the place its
outer run keeps.

### Awaited Tasks

A service that awaits another task's run keeps its own guest thread meanwhile.
Once such services hold every guest thread, the runs they await never start.

| A service that | Under every guest thread held |
|---|---|
| starts a run itself | raises `Kobako::TrapError` at once |
| awaits a run another task or `Thread` starts | waits for good, until something interrupts it |

`timeout` ends no wait of a service's own. So give that wait a deadline, or
bound the outer runs below `Kobako.max_guest_threads` with a semaphore.

## Waits in Callbacks

A Ruby filesystem's callback, or a mount's block, runs while the run holds that
filesystem's directory lock. Waiting there on a `Thread` that needs the same
filesystem stops both, until a run's `timeout` or an interrupt.

Only a filesystem runs share is at risk, as an overlay's layer is. One mounted
directly is built afresh for each run.

| In a callback | Effect |
|---|---|
| work on the calling `Thread` alone | safe |
| a `Mutex`, `Thread#join`, or `Queue#pop` on a `Thread` running a sandbox on the filesystem | both `Thread`s wait |
| a run whose mounts lead back to this filesystem | two such runs may wait on each other |
| a run on another `Fiber`, with no `Fiber` scheduler, reaching this filesystem | refused at once as a deadlock |
| the same under a scheduler, resumed and waited on | waits until its `timeout` |

Either of these keeps a callback safe:

- run no sandbox while holding a lock the callback takes
- give the callback's wait a deadline, past which its change is refused

## Forking

A forked child keeps only the `Thread` that forked, so a lock a run held would
stay held there. Once a sandbox is built, `Kernel#fork`, `IO.popen("-")`, and
`Process.daemon` raise while any run is in progress.

| Fork | Outcome |
|---|---|
| while no run is in progress, as a preloading server does | forks at once |
| while a run on any `Thread` is in progress | raises `RuntimeError`; fork again once it ends |
| while a run of the same `Thread` waits for a guest thread or a fork | the same |
| on macOS, after a guest's HTTPS | raises `RuntimeError` naming that server |

The error is no `Kobako::Error`, so a `rescue` for a failed run never takes it.
A run left on a suspended `Fiber` is in progress still.

On macOS, a preloading server forks before any guest makes an HTTPS request.
Under Pitchfork, kobako calls `Pitchfork::Info.no_longer_fork_safe!` once the
first such run ends, and Pitchfork forks from another worker.

### Runs During Forks

A run started while a fork is under way waits for it. One on the forking
`Thread` raises `Kobako::TrapError`, as the fork waits for it.

| Watch for | Because |
|---|---|
| a `fork(2)` another C extension makes | it skips the check; make it while no run is in progress |
| a `_fork` hook that stops a service | the fork may still raise; restart the service in `ensure` |
| a `_fork` hook or a trap handler awaiting another `Thread`'s run | that run waits for the fork, which waits for it |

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
