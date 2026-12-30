# Resource Limits

Each invocation runs under caps fixed when the sandbox is built. A cap reached
affects that run alone, and the sandbox serves the next one unharmed.

```ruby
sandbox = Kobako::Sandbox.new(
  timeout: 5.0,                   # seconds
  cpu_timeout: 1.0,               # seconds
  setup_timeout: 2.0,             # seconds
  memory_limit: 10 * 1024 * 1024, # bytes
  stdout_limit: 64 * 1024,        # bytes
  stderr_limit: 64 * 1024,        # bytes
  open_file_limit: 16             # descriptors
)
```

Pass `nil` to any cap to switch it off. [Security Model](security.md) says
which caps stay uncapped either way.

## Two Timeouts

`timeout` caps the whole run, and `cpu_timeout` caps only the time the guest
itself runs. Set both: a short `cpu_timeout` stops a script that computes too
long, and a longer `timeout` leaves room for a slow service or network.

| Time spent | `timeout` | `cpu_timeout` |
|---|---|---|
| the guest computing, a block a service yields to included | counts | counts |
| starting the guest, and a built-in filesystem's work | counts | counts |
| a guest's sleep, and a wait on the network, a pipe, or a lock | counts | does not |
| a service, a Ruby filesystem, a mount block, a network policy | counts | does not |

Only `timeout` ends a guest that waits, so a run with `cpu_timeout` alone can
wait without end. The guest rescues neither. Relay one message for both to a
script's author, so the cap that ended a run tells them nothing of the host.

## Cap Defaults

Every cap but `setup_timeout` measures one run, so a reused sandbox never
accumulates against one.

| Cap | Default | Measures | Reached |
|---|---|---|---|
| `timeout` | 60.0 s | the whole run | `Kobako::TimeoutError` |
| `cpu_timeout` | none | `usage.cpu_time` | `Kobako::CpuTimeoutError`, a `Kobako::TimeoutError` |
| `setup_timeout` | 10.0 s | starting a guest binary the first time it loads, without compiling | `Kobako::SetupError` at `new` |
| `memory_limit` | 4 MiB | growth past what the guest binary declares | `Kobako::MemoryLimitError` |
| `stdout_limit`, `stderr_limit` | 1 MiB each | what the guest writes there | output clipped; `Errno::EPIPE` in the guest |
| `open_file_limit` | 16 | descriptors held at once | `Errno::EIO` in the guest, `Errno::EMFILE` for a socket |
| `open_connection_limit` | 6 | sockets, requests, and lookups open at once | `Errno::EAGAIN` in the guest |
| `connection_limit` | 50 | lookups, dials, and requests made | `Errno::EAGAIN` in the guest |

## Host Overhead

What the host holds for a run sits outside `memory_limit`. Add these up for one
run's worst case, then multiply by the runs you let in at once.

| Held for the run | Count | Each at most |
|---|---|---|
| a socket's queues | `open_connection_limit` | 64 KiB each way |
| an HTTP response body | `open_connection_limit` | 192 KiB |
| an HTTP request body | `open_file_limit` | 64 KiB |
| a header list, or a response's head | `open_file_limit` | 128 KiB |
| a listing | `open_file_limit` | the directory's names |
| a stream `#open` pipes | up to three | 64 KiB |
| a WASI handle on no file | 1,000,000 | about 130 bytes |
| a copy of guest data in one host call | one | `memory_limit`, or 128 MiB with none |
| a message to or from the guest | one each way per call | 16 MiB |

A run a service starts is counted apart. The host kernel's own socket buffers
come on top, up to about 10 MiB per connection on Linux's defaults.

## Host Descriptors

Every run and the host app share one process's descriptors, so
`open_file_limit` keeps one run from taking them all.

| Held by the run | Counts |
|---|---|
| the standard streams and the root | 4 |
| a file, a socket, an HTTP request, a lookup | 1 each |
| a directory a script is listing | 2 |

So the default of 16 leaves six files open beside six connections. The host
holds more than the count for an overlay directory: one for each `Bind` layer
holding it.

Besides its runs, the process keeps up to 64 directories for its `Bind`s and up
to 64 connections [past their runs](#unsent-bytes). Set the process's own limit,
as `ulimit -n`, above all of these together.

## Network Caps

A connection past a cap raises `Errno::EAGAIN` in the guest, and a lookup
`Socket::ResolutionError`. The script goes on.

`connection_limit` counts each attempt that leaves the host, failed ones
included. One your rules refuse never leaves, so it spends nothing.
`open_connection_limit` counts what is open now. A connection closed with bytes
unsent stays open until its peer takes them.

| Use | Spends | Fits in 50 |
|---|---|---|
| a request to a name | 1, and 1 more for each further address tried | 50 requests |
| a socket to a new name | 2, its lookup and dial | 25 sockets |
| a socket to a name already looked up | 1 | 49 sockets in all, the first included |

No default bounds the connections of every sandbox together. In Ruby, bound the
runs you let in at once. A Rust host app can set the process's limit, past which
the next connection is refused:

```rust
kobako::net::process_connections().set_limit(Some(2048));
```

### Unsent Bytes

A run ends without waiting for a slow peer, and the process goes on sending what
its connections still hold.

| What cuts it short | The peer reads |
|---|---|
| about 102 seconds pass since the run ended | a reset |
| 64 other connections already send past their runs | a reset |
| the host app's process exits | a plain end, with up to 64 KiB missing |

A script that must know its bytes arrived reads its peer's answer before it ends.

## Usage Report

`Execution#usage` reports what a run consumed. After a failure, read it from the
error's `execution`, which is `nil` when the guest never started.

```ruby
usage = sandbox.eval(script).usage
usage.wall_time   # => Float seconds from setting the guest up to its return
usage.memory_peak # => Integer bytes grown, never past memory_limit
usage.cpu_time    # => Float seconds of the wall time the guest ran
usage.delays      # => { io: { count: 1, total: 0.02 }, lock: { ... }, gvl: { ... } }
```

The wall time less the cpu time is the time the guest waited: its delays, its
own sleeps, and callbacks. The cpu time is elapsed time too, so a busy host
raises it.

| Delay | A wait on |
|---|---|
| `:io` | a socket, a pipe, an HTTP exchange, or a lookup |
| `:lock` | a lock another run holds |
| `:gvl` | the GVL, to take it back under `gvl: :hold`; Ruby only |

A run slow from outside but short in wall time waited before its guest started,
as for a guest thread. [Concurrency](concurrency.md) sets how many there are.

## Isolation Profile

`profile:` requests the isolation profile, and the default `:hermetic` is the
strictest. Construction raises `Kobako::SetupError` on a runtime weaker than
the request.

```
:permissive   <   :hermetic (default)
live clock        frozen clock
live entropy      constant entropy
```

Neither profile gives the guest an ambient filesystem, environment, or network.
What each profile reveals is in [Security Model](security.md).

## Rust SDK

`Options` holds the same caps as `Option` fields of its `limits`, and
`Options::default()` carries the Ruby defaults. `None` switches a cap off.
`Options` is non-exhaustive, so start from the default and set each field.

```rust
let mut options = Options::default();
options.limits.timeout = Some(Duration::from_secs(5));
options.limits.memory_limit = Some(10 * 1024 * 1024);
options.limits.open_file_limit = Some(16);
options.profile = Profile::Hermetic;
let sandbox = Sandbox::new("kobako.wasm", options)?;
```

| Ruby | Rust |
|---|---|
| `TimeoutError`, `CpuTimeoutError`, `MemoryLimitError` | `Error::Timeout`, `Error::CpuTimeout`, `Error::MemoryLimit` |
| `SetupError` | `Error::Setup` |
| `usage.wall_time`, `usage.memory_peak`, `usage.cpu_time` | `execution.usage().wall_time`, `.memory_peak`, `.cpu_time` |
| `usage.delays[:io]`, `[:lock]` | `.delays.io`, `.delays.lock` |
