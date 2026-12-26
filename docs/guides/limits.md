# Resource Limits

Each invocation runs under caps fixed when the sandbox is built. A cap reached
stops that run alone, and the sandbox serves the next one unharmed.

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
wait without end. Both end the run at once, and the guest rescues neither.
Neither message carries a quantity. Relay one message for both to a script's
author, so the cap that ended a run tells them nothing of the host.

## Cap Defaults

Each cap has a default and its own way to end a run.

| Cap | Default | Reached |
|---|---|---|
| `timeout` | 60.0 s | `Kobako::TimeoutError` |
| `cpu_timeout` | none | `Kobako::CpuTimeoutError`, a `Kobako::TimeoutError` |
| `setup_timeout` | 10.0 s | `Kobako::SetupError` at `new` |
| `memory_limit` | 4 MiB | `Kobako::MemoryLimitError`, once the guest cannot free room |
| `stdout_limit`, `stderr_limit` | 1 MiB each | output clipped; `Errno::EPIPE` in the guest |
| `open_file_limit` | 16 | `Errno::EIO` in the guest for a file or a listing, `Errno::EMFILE` for a socket |
| `open_connection_limit` | 6 | `Errno::EAGAIN` in the guest |
| `connection_limit` | 50 | `Errno::EAGAIN` in the guest |

## Cap Scope

Each cap measures one span, so a reused sandbox never accumulates against a
global budget.

| Cap | Measures |
|---|---|
| `timeout` | wall time inside the guest, service calls included |
| `cpu_timeout` | the run's `usage.cpu_time` |
| `setup_timeout` | instantiating a guest binary to check the host can call it, not compiling it |
| `memory_limit` | memory, table, and GC heap growth past what the guest binary declares |
| `open_file_limit` | each file, listing, socket, lookup, HTTP request, and header list one run holds |

`setup_timeout` applies the first time a path is loaded, and later sandboxes on
that path skip the check.

## Host Overhead

What the host holds for a run sits outside `memory_limit`, as a virtual
machine's runtime sits outside its RAM. Each kind is a count the run already has
times a fixed size. A host app adds them up for one run's worst case.

| Held for the run | Count | Each at most |
|---|---|---|
| a socket's queues | `open_connection_limit` | 64 KiB each way |
| an HTTP request body, sent or not | `open_file_limit` | 64 KiB |
| an HTTP response body | `open_connection_limit` | 64 KiB and one 128 KiB read |
| an HTTP response's head | `open_file_limit` | 128 KiB |
| a header list, an unsent request | `open_file_limit` | 128 KiB |
| a TLS session | `open_connection_limit` | rustls's bounded buffers |
| a listing | `open_file_limit` | the directory's names |
| a WASI handle on no file, as a pollable | 1,000,000 | about 130 bytes |
| a stream `#open` pipes | up to three | 64 KiB, an output's past the run until the host app reads or closes it |
| a name's virtual addresses | the run | 131070 addresses |
| one host call's copy of guest data | one at a time | `memory_limit`, or 128 MiB with none |
| a message to or from the guest | one each way per call | 16 MiB |

A nested run from a service is a run of its own, counted apart. The host
kernel's socket buffers grow as the host's `tcp_rmem` and `tcp_wmem` allow, up
to about 10 MiB per connection on Linux.

## Host Descriptors

Every run and the host app share one process's descriptors, so the default of
16 keeps one run from taking them all. The cap counts descriptors, as Linux's
`RLIMIT_NOFILE` does, so the host holds more than it counts in three
places.

| Held by the run | Counts | The host holds |
|---|---|---|
| the standard three and the root | 1 each | — |
| a standard stream `#open` pipes | 1, as above | its pipe end, an output's until the host app reads or closes it |
| a file, a socket, an HTTP request, a lookup | 1 each | — |
| a directory a script is listing | 2, itself and its names | — |
| an overlay directory | 1 | a directory for each `Bind` layer holding it |
| a connection closed with bytes unsent | 0 | its socket and its charge to `open_connection_limit`, until the peer takes them |

Sixteen leaves twelve past the standard three and the root, so six files stay
open with every connection open.

### Process Descriptors

Besides each run's own, the process's `Bind`s keep up to 64 host directories
between them for walks. Those give way whenever the host runs out, and a `Bind`
the host app let go of holds its root until Ruby collects it. Up to 64
connections more go on [sending past their runs](#unsent-bytes).

| Choose | Because |
|---|---|
| `open_file_limit` above what the host leaves | each run's descriptors stay its own |
| a higher process limit, as `ulimit -n` | collected `Bind`s and runs fit beside the host app |

## Network Caps

Three limits bound the guest's connections and its name lookups. A
connection past any of them raises `Errno::EAGAIN` in the guest, a lookup
`Socket::ResolutionError` for `EAI_AGAIN`, and the script goes on.

| Limit | Measures |
|---|---|
| `open_connection_limit` | each dialed socket, request, and lookup one run holds open at once |
| `connection_limit` | each lookup, dial, and request one run makes, failed ones included |
| the process's | every sandbox's open connections together, none by default |

`connection_limit` counts what leaves the host, as a Worker counts its
subrequests. A request spends one for its lookup and first address, and one more
for each further address. An attempt a policy or the endpoints refuse spends
nothing.

| Use | Spends | Fits in 50 |
|---|---|---|
| a request to a name | 1 | 50 requests |
| a request whose kth address answers | k | 50 / k requests |
| a socket to a new name | 2, its lookup and dial | 25 sockets |
| a socket to a name already looked up | 1 | 49 sockets after the first |

What every sandbox holds together is the host app's to size, through how many
runs it lets in at once times `open_connection_limit`. Up to 64 more may still
be [sending past their runs](#unsent-bytes). Only a Rust host app sets the
process's limit, which counts those too. Lowering it closes nothing already
open, and the next connection is refused.

```rust
kobako::net::process_connections().set_limit(Some(2048));
```

### Unsent Bytes

A run ends without waiting for a slow peer. The process sends what its
connections still hold, so the peer reads all a script wrote.

| What cuts it short | The peer reads |
|---|---|
| about 102 seconds pass since the run ended | a reset |
| 64 other connections already send past their runs | a reset |
| the host app's process exits | a plain end, with up to 64 KiB missing |

A script that must know its bytes arrived reads its peer's answer before it ends.

## Usage Report

`Execution#usage` reports what a run consumed, as Linux's `rusage` reports a
task. A rescued trap of a run that started reports it just as a completed run
does.

```ruby
usage = sandbox.eval(script).usage
usage.wall_time   # => Float seconds from setting the guest up to its return
usage.memory_peak # => Integer bytes grown, never past memory_limit
usage.cpu_time    # => Float seconds of the wall time the guest ran
usage.delays      # => { io: { count: 1, total: 0.02 }, lock: { ... }, gvl: { ... } }
```

The wall time splits as below. The cpu time adds up wall time, so a thread the
OS put aside still counts; it is not the OS's CPU time.

```
wall_time
├─ cpu_time      the guest computing, and kobako's work for it
└─ pause         wall_time − cpu_time
   ├─ delays     io, lock, gvl: a wait on a resource
   └─ the rest   the guest's own sleeps, callbacks
```

| Delay | A wait on |
|---|---|
| `:io` | a socket, a pipe, an HTTP exchange, or a lookup, even one that times out |
| `:lock` | a lock another run holds |
| `:gvl` | the GVL a run keeping it takes back; Ruby only |

A sampled run's `sandbox:invocation` span lasts longer than its wall time by
what no usage counts, before and after the guest. Before
`sandbox:instantiate`, a run waits for a guest thread when all
`Kobako.max_guest_threads` are busy. It also waits out a fork in progress,
and builds what its mounts and egress entries grant. `sandbox:guest` reads the
answer outside the wall time, then the answer returns to the calling Ruby
thread. A run slow from outside but short in wall time waited before the
guest; [Concurrency](concurrency.md) sets how many guest threads there are.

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
