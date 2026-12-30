# Concurrency

A web server or a job worker runs many scripts at once.

This guide shows how to share a sandbox between threads, how many runs to allow,
and which waits get stuck.

## Share One Sandbox

A sandbox keeps nothing from a run, so build it once and use it from every
`Thread`. Give it only what every request may reach, and add the rest in the
run's block:

```ruby
SANDBOX = Kobako::Sandbox.new.mount("/data", Kobako::Filesystem::Tmpfs.new)

threads = requests.map do |request|
  Thread.new do
    SANDBOX.eval(request.script) { |ctx| ctx.mount("/data", request.files, access: :read_write) }
  end
end
threads.map { |thread| thread.value.value }
```

A service bound on the sandbox is called from many `Thread`s, so it must be
thread-safe. One bound on `ctx` serves that run alone. A `ctx` can fill only a
path or a name the sandbox declared.

## Set the Run Limit

`Kobako.max_guest_threads` is how many scripts the whole process runs at once,
one for each CPU by default. A run past it waits its turn.

```ruby
Kobako.max_guest_threads = 100
```

A run counts until it ends, even while its service waits on a remote API. So
with slow services the default leaves runs waiting beside idle CPUs. Set the
limit to the runs you start each second, times the seconds each takes. Fifty
runs a second of two seconds each need at least 100.

A run started inside a service counts as one more. Scripts that only compute
gain nothing past the number of CPUs. `sandbox.stat(:waiting_runs)` says how many
wait now, and that wait is no part of a run's `timeout`.

## Choose a GVL Mode

By default, scripts share Ruby's GVL as `Thread`s do. So scripts that compute take
as long together as one after another. With `gvl: :release` they use every core:

```ruby
sandbox = Kobako::Sandbox.new(gvl: :release)
```

Each service call then takes the GVL back, which costs a little. Keep the
default for scripts that mostly call services. A script that waits, as on the
network, lets other `Thread`s run in either mode.

## Use a Fiber Scheduler

`Fiber`s of one `Thread` can run scripts side by side under [a scheduler such as
Async](../../examples/async-io/). Use `gvl: :release`, or a computing script stops the other `Fiber`s.

```ruby
sandbox = Kobako::Sandbox.new(gvl: :release)
limit = Async::Semaphore.new(Kobako.max_guest_threads * 4)
Sync do |task|
  scripts.map { |script| task.async { limit.acquire { sandbox.eval(script).value } } }.map(&:wait)
end
```

Each waiting `Fiber` holds two file descriptors, so the semaphore keeps a long
list of scripts from using them all. Acquire it around the outermost run only.
A run inside a service would wait for the place its outer run holds.

## Stop a Run

`timeout:` ends a run that takes too long. To end one yourself, raise into its
`Thread`, or into the waiter `#open` returned:

```ruby
worker = Thread.new { sandbox.eval("loop {}") }
worker.raise(Interrupt)
```

The script stops at once and the run raises what you raised. While a service
runs, the service takes it first, as any Ruby code would.

## Avoid Stuck Waits

A `timeout` ends a script, never your own Ruby code. These waits get stuck:

| What waits | How long | Do instead |
|---|---|---|
| services awaiting other `Thread`s' runs, with the limit full | for good | give each wait a deadline |
| a Ruby filesystem's callback awaiting a `Thread` whose run uses that filesystem | until that run's `timeout` | give the wait a deadline |
| a script that never ends, with `timeout: nil` | for good | set a `timeout` |

A run left on a suspended `Fiber` holds its place too. Resume the `Fiber` until
the run ends.

## Fork a Process

Fork while no run is in progress, as a preloading server does:

```ruby
SANDBOX = Kobako::Sandbox.new
fork { SANDBOX.eval("1 + 1") }
```

Beside a run, `fork` and `Process.daemon` raise, since the child would keep that
run's locks for ever.

On macOS, fork before any script makes an HTTPS request, as macOS cannot verify
certificates in a child forked later. Pitchfork is told on its own, and forks from
another worker.

kobako cannot see a fork a C extension makes itself. Make it while no run is in
progress.

## Errors

These come from the host app or its machine, never from the script.

| Raised | When | Do |
|---|---|---|
| `Kobako::TrapError` | a service starts a run while the limit is full | raise the limit |
| `Kobako::TrapError` | a trap handler or a finalizer starts a run inside another | start it on a `Thread` |
| `Kobako::TrapError`, or `Kobako::SetupError` from `new` | the process is out of threads, address space, or descriptors | lower the limit, or raise the process's own |
| `RuntimeError` | a fork beside a run | fork again once it ends |
| `RuntimeError` | a fork after a script's HTTPS, on macOS | fork before it |
| `ArgumentError` | the limit is set below two | set two or more |

## Known Limits

Some Rubies and platforms limit what kobako can do.

| Where | What happens | Do |
|---|---|---|
| Ruby 3.3 | `Thread.new` hangs the process once it is out of threads | move to Ruby 3.4 |
| Ruby 3.3 to 4.0 with `RUBY_MN_THREADS=1` | Ruby itself may crash or hang | leave it off, or move to Ruby 4.1 |
| Windows, a scheduler without `blocking_operation_wait` | a run stops the other `Fiber`s | use a scheduler that has it |

## Rust SDK

Share an `Arc<Sandbox>` between threads. A bound `Receiver` is `Send + Sync`, so
the compiler checks the thread safety Ruby leaves to you.

```rust
let sandbox = Arc::new(sandbox);
let handles: Vec<_> = (0..4)
    .map(|_| {
        let sandbox = Arc::clone(&sandbox);
        thread::spawn(move || sandbox.eval("1 + 1"))
    })
    .collect();
```

The SDK does not check forks, so fork only while no run is in progress. On
macOS, a forked child runs sandboxes only with the `posix-signals-on-macos`
feature on. An engine you build yourself must choose the same, or building it
panics.
