# Resource Limits

A script may loop for ever, fill memory, or open too many connections.

This guide shows how to bound each run, how much your host needs, and what
happens once a limit is reached.

## Set the Limits

Every limit is an option of the sandbox and has a default, so set only what your
scripts need:

```ruby
sandbox = Kobako::Sandbox.new(
  timeout: 5,                     # seconds
  cpu_timeout: 1,                 # seconds
  memory_limit: 10 * 1024 * 1024  # bytes
)
```

Each run starts from zero, so reusing a sandbox never uses a limit up. Reaching
one affects that run alone. `nil` switches a limit off; [Security
Model](security.md) says what a script can then cost you.

## Limit Time

`timeout` counts the whole run. `cpu_timeout` counts only the script's own
computing, not its waits or your services. Set both: a short `cpu_timeout` stops
a busy loop early, and a longer `timeout` leaves room for a slow API.

```ruby
begin
  sandbox.eval(script)
rescue Kobako::TimeoutError
  "The script took too long."
end
```

`Kobako::CpuTimeoutError` is a `Kobako::TimeoutError`, so one `rescue` takes
both. A script cannot rescue either. With `cpu_timeout` alone, a script that
waits never ends.

## Limit Memory

`memory_limit` bounds what a script allocates, 4 MiB by default. Past it, the run
raises `Kobako::MemoryLimitError`, unless the script rescues `NoMemoryError` and
goes on with less.

The host holds more than that for a run. Add these up, then multiply by the runs
you allow at once:

| For each | The host holds at most |
|---|---|
| run | `memory_limit` twice, `stdout_limit`, `stderr_limit`, and 32 MiB for each call in progress |
| open connection | 320 KiB, and the kernel's own socket buffers |
| open file or HTTP request | 192 KiB, or the names of a directory it lists |

A script set on filling the host can also make a million WASI handles, about
130 MB. Leave room for that when you run hostile scripts.

## Limit Output

`stdout_limit` and `stderr_limit` keep 1 MiB each by default. What a script
writes past it is dropped, and the script gets `Errno::EPIPE`.

```ruby
execution = sandbox.eval(script)
execution.stdout            # what fit
execution.stdout_truncated? # => true once the limit was reached
```

## Limit Files

`open_file_limit` is how many descriptors a script holds at once, 16 by default.
The standard streams and the root take four. Each file, socket, HTTP request, or
lookup takes one, and a directory being listed two.

```ruby
sandbox = Kobako::Sandbox.new(open_file_limit: 32)
```

All runs share your process's own limit. Set `ulimit -n` above `open_file_limit`
times the runs you allow at once, plus 128 that kobako keeps, and what your app
uses. An overlay's directory needs one more for each further `Bind` layer.

## Limit Connections

Two limits bound a script's network use:

| Limit | Default | Counts |
|---|---|---|
| `open_connection_limit` | 6 | what is open at once |
| `connection_limit` | 50 | every request, dial, and name lookup, failed ones too |

An HTTP request spends one of the 50. A `TCPSocket` to a new name spends two, its
lookup and its dial. An address your rules refuse spends nothing.

No limit covers all sandboxes together in Ruby, so bound the runs you allow at
once. In Rust, `kobako::net::process_connections().set_limit(Some(2048))` does.

### Unsent Data

A run ends without waiting for a slow peer. kobako goes on sending for about 102
seconds, for up to 64 connections, and only while your process lives. So a
script that must know its data arrived reads the peer's answer before it ends.

```ruby
socket.write(data)
socket.gets # the peer answers once it has the data
```

## Measure a Run

`usage` tells what a run spent, so you can choose limits from real scripts:

```ruby
usage = sandbox.eval(script).usage
usage.wall_time   # => 0.35, seconds in all
usage.cpu_time    # => 0.02, seconds the script computed
usage.memory_peak # => 524288, bytes
usage.delays      # => { io: { count: 1, total: 0.3 }, lock: { ... }, gvl: { ... } }
```

After a failure, read it from `error.execution&.usage`. A run that feels slow but
has a short `wall_time` waited before it started. [Concurrency](concurrency.md)
says how to allow more runs.

## Choose a Profile

The bundled guest gives scripts no clock and no randomness. The profile matters
for a program you run with [`#open`](commands.md), or a guest binary of your own:

```ruby
sandbox = Kobako::Sandbox.new(profile: :permissive)
```

The default, `:hermetic`, freezes the clock and makes randomness constant, so a
run repeats and learns nothing of the host. Use `:permissive` for a program that
sleeps, tells the time, or needs real randomness.

## Errors

The first four reach your code. The script meets the rest, and may rescue them
and go on.

| Limit | Default | Raised |
|---|---|---|
| `timeout` | 60 s | `Kobako::TimeoutError` |
| `cpu_timeout` | none | `Kobako::CpuTimeoutError` |
| `memory_limit` | 4 MiB | `Kobako::MemoryLimitError` |
| `setup_timeout` | 10 s | `Kobako::SetupError` from `new`, when a guest binary is slow to start |
| `stdout_limit`, `stderr_limit` | 1 MiB each | `Errno::EPIPE` |
| `open_file_limit` | 16 | `Errno::EIO`, or `Errno::EMFILE` for a socket |
| `open_connection_limit`, `connection_limit` | 6, 50 | `Errno::EAGAIN`, or `Socket::ResolutionError` for a lookup |

## Rust SDK

`Options::default()` carries the same defaults. Start from it and set each field;
`None` switches a limit off.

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
