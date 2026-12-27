# Invocations

An invocation is one run of guest code, by `#eval`, `#run`, or `#open`. It leaves an
`Execution`, the frozen record of what the run produced, wrote, and consumed.

```
setup (a) --> seal --> invocation 1 --> Execution
                   +-> invocation 2 --> Execution
                   +-> ...
```

- (a) `bind`, `mount`, `egress`, `preload`, `install`, and `flag`.

A sandbox keeps nothing from one invocation to the next, so the same sandbox
serves many of them.

## Invocation Lifecycle

The first invocation seals the sandbox. Services, mounts, network
entries, snippets, and flags then stay fixed, and a later registration raises
`FrozenError`.

Each invocation then takes these steps:

1. Resolve this run's bindings: `ctx.bind`, `ctx.mount`, `ctx.egress`, and extension providers.
2. Start from the canonical boot state, baked into the guest binary at build time.
3. Replay the preloaded snippets in insertion order.
4. Run `eval(source)` or `run(:Target, *args, **kwargs)`.
5. Return the run's `Execution`.
6. Discard the instance, which invalidates its handles and zeroes its memory.

For workloads that must stay apart, build a sandbox per scope: per tenant, per
submission, per agent session. The engine and the compiled guest binary are
cached per process, so another sandbox costs little.

## Execution Record

An `Execution` carries the guest value beside the run's output and usage.

```ruby
execution = sandbox.eval(<<~RUBY)
  puts "hello"
  warn "be careful"
  42
RUBY

execution.value  # => 42
execution.stdout # => "hello\n"
execution.stderr # => "be careful\n"
execution.usage.memory_peak # => bytes the run grew
```

| Reader | Holds |
|---|---|
| `#value` | the last expression; `nil` on a failed run |
| `#stdout`, `#stderr` | what `puts`, `print`, `p`, `warn`, `$stdout`, and `$stderr` wrote |
| `#stdout_truncated?`, `#stderr_truncated?` | whether that stream reached its cap |
| `#usage` | the wall time, cpu time, peak memory, and delays the run spent |
| `#failed?` | whether the run failed |

`#failed?` tells apart two `nil` values: a last expression that was `nil`, and
a run that produced none.

## Error Handling

A run that reaches the guest either returns an `Execution` or raises one of
three classes. You route faults by class, never by message. A mistake in the
call itself raises before the run, as a Ruby core method raises it:
`TypeError`, `ArgumentError`, or `RangeError`.

```ruby
begin
  sandbox.eval(script)
rescue Kobako::TrapError
  # The engine stopped the guest, a cap included, or the host could not start it.
rescue Kobako::ServiceError
  # A Service call failed and the script did not rescue it.
rescue Kobako::SandboxError => e
  # The script raised, did not compile, or returned an unrepresentable value.
  logger.warn(e.execution.stderr)
end
```

Each error carries the failed run's `Execution` on `#execution`, with its output
and usage. A refusal before the guest ran leaves `#execution` `nil`.

### Error Classes

Each subclass narrows one of the three roots.

| Class | Parent | Raised when |
|---|---|---|
| `TimeoutError` | `TrapError` | `timeout` ran out |
| `CpuTimeoutError` | `TimeoutError` | `cpu_timeout` ran out |
| `MemoryLimitError` | `TrapError` | `memory_limit` ran out |
| `NoServiceError` | `ServiceError` | nothing callable is bound there |
| `ServiceArgumentError` | `ServiceError` | the call would not bind |
| `HandleExhaustedError` | `SandboxError` | One invocation issued 1,000,000 handles |
| `BytecodeError` | `SandboxError` | preloaded bytecode failed validation |
| `UnsupportedFlagError` | `SandboxError` | a critical flag is unrecognised |
| `UndefinedEntrypointError` | `SandboxError` | `#run` named no snippet's constant |
| `ExitError` | `SandboxError` | the script ended its process with `exit!`; `#status` holds its status |

A `NoServiceError` also covers a dead handle and a method the guest may not
call. A `ServiceArgumentError` also covers a service raising `ArgumentError`.

### Guest Failures

A `SandboxError` or `ServiceError` from the guest carries where it happened.

| Reader | Holds |
|---|---|
| `#origin` | which side the failure came from |
| `#class_name` | the guest exception's class name |
| `#backtrace_lines` | the guest backtrace |

In mruby, a bare `raise` inside a `rescue` raises a new `RuntimeError`. A
script that writes `raise error` keeps the first one's class and message.

### Host Exceptions

A service, a mount's block, a Ruby filesystem, or an egress entry's policy or
credential is your code running inside the run. What it raises splits by class.

| Raised by your code | Result |
|---|---|
| a `StandardError` | the guest sees a failure it may rescue |
| `Interrupt`, `exit`, `throw`, `Timeout` | the run ends; the invocation raises it as is |

Ruby cannot tell an exception your code raised from one another `Thread` sent
while it ran. So a `Thread#raise` landing in a service follows the same split:
a `StandardError` reaches the guest. To stop a run from another `Thread`, raise
one outside `StandardError`, as `Timeout.timeout(n)` does.

## Processes

`#open` runs the guest as a process beside the caller, as `Open3.popen3` runs
a command. The guest takes its arguments as `ruby` does, and reads its input as
you write it.

```ruby
stdin, _, _, waiter = sandbox.open("-e", code, out: :capture, err: :capture)
stdin.write(csv)
stdin.close
status = waiter.value
status.exitstatus       # => 0
status.execution.stdout # => what the script printed
```

| Stream | Values | Besides `:pipe` |
|---|---|---|
| `in:` | `:pipe`, `:null` | reads its end at once |
| `out:`, `err:` | `:pipe`, `:capture` | keeps the output on `status.execution` |

A stream not piped answers `nil` in place of its `IO`, and a piped output is
`nil` on the `Execution`. Piping the stdin alone keeps any output pipe from
filling while you write.

| Ends with | `waiter.value` |
|---|---|
| the script's end | status 0 |
| `exit` or `exit!` | the low byte of its status; `true` is 0, `false` is 1 |
| an exception escaping it, or a wrong argument | status 1, the message on the stderr |
| no program named | status 2; the stdin is never the source |
| a trap, a deadline, a memory budget, or what you raise into `waiter` | raises it, as `#eval` does |

| Pitfall | What happens |
|---|---|
| the stdin never closed | the guest waits for its end until `timeout` |
| a piped output never read | the guest's write waits until `timeout` |
| a callback reading the caller's thread locals | sees the waiter's, which are empty; pass state through `ctx.bind` |

A service, a mount's block, a Ruby filesystem, and an egress entry's policy
or credential all run on the waiter.
`Fiber[]` storage carries over, as `Thread.new` copies it.

A guest binary that is a program of its own runs through `#open` too, which
[Commands](commands.md) covers.

## Rust SDK

`eval` and `run` return `Result<Execution, Error>`. The outer `Err` means the
guest never started, while a guest failure rides inside the `Execution`.

```rust
let execution = sandbox.eval(script)?;     // Err: the run never started
match execution.value() {                  // Err: the run failed
    Ok(value) => println!("{value:?}"),
    Err(kobako::Error::Service(failure)) => eprintln!("{}", failure.message),
    Err(other) => eprintln!("{other}"),
}
let _ = (execution.stdout(), execution.usage());
```

| Ruby | Rust `Error` |
|---|---|
| `TimeoutError`, `CpuTimeoutError`, `MemoryLimitError`, `TrapError` | `Timeout`, `CpuTimeout`, `MemoryLimit`, `Trap` |
| `SandboxError`, `BytecodeError`, `UnsupportedFlagError` | `Sandbox`, `Bytecode`, `UnsupportedFlag` |
| `ExitError` | `Exit` |
| `ServiceError` | `Service` |
| `TypeError`, `ArgumentError`, `RangeError` before the run | `Argument` |
| `FrozenError` after the seal | `Sealed` |
| `SetupError` | `Setup` |

A `Failure` carries `name`, `message`, and `backtrace`. `Error` is
non-exhaustive, so keep a wildcard arm.

A process's `exit!` is a status on both sides, yet only a Codec writes a
payload. So Rust's `ExitStatus::execution` carries it as `Err(Exit)`, where
Ruby's waiter answers a status; read it through `ExitStatus::code`.
