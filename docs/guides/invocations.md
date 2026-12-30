# Invocations

An invocation is one run of guest code.

This guide shows the three ways to run some, how to read what it produced, and
how to tell why it failed.

## Run a Script

`eval` runs a script and returns an `Execution`. The script's last expression is
its `value`:

```ruby
execution = sandbox.eval(<<~RUBY)
  puts "hello"
  6 * 7
RUBY

execution.value  # => 42
execution.stdout # => "hello\n"
execution.stderr # => ""
execution.usage.memory_peak # => bytes the run used
```

The value must be plain data, such as a number, a `String`, an `Array`, or a
`Hash`. An object your own service handed the script comes back too. Anything else
raises `Kobako::SandboxError`.

## Run a Method

[Preload code once, then call it](../../examples/serverless/) with arguments. Ruby values pass as they are, so
you never build a script from user input:

```ruby
sandbox.preload(code: 'Greet = ->(name, options) { "#{options[:greeting]}, #{name}" }', name: :Greet)
sandbox.run(:Greet, "alice", greeting: "hi").value # => "hi, alice"
```

`run` calls `call` on the constant you name. Keywords arrive as one `Hash` at the
end, so a method that declares `greeting:` fails. [Snippets](snippets.md) covers
`preload`.

## Reuse the Sandbox

Every run starts afresh: no variable, constant, or object lasts to the next. So
one sandbox serves as many runs as you like.

```ruby
sandbox.eval("$count = 1")
sandbox.eval("$count").value # => nil
```

Finish every `bind`, `mount`, `egress`, `preload`, `install`, and `flag` before the
first run. Each raises `FrozenError` after it. Pass what changes from run to run
through the block of `eval`, `run`, or `open`.

## Handle Failures

A failed run raises one of three errors, by whose fault it is:

```ruby
begin
  sandbox.eval(script)
rescue Kobako::TrapError
  # kobako stopped it, as at a timeout or a memory limit
rescue Kobako::ServiceError
  # your service failed, and the script did not rescue it
rescue Kobako::SandboxError => error
  # the script failed: it raised, or did not compile
  logger.warn("#{error.class_name}: #{error.message}\n#{error.backtrace_lines.join("\n")}")
end
```

`error.execution` holds the failed run's output and usage, or `nil` when the
script never started. A wrong argument to `eval` or `run` itself raises
`TypeError` or `ArgumentError`, as in Ruby.

### Narrower Errors

Rescue one of these when you treat it apart:

| Error | Under | When |
|---|---|---|
| `TimeoutError`, `MemoryLimitError` | `TrapError` | a [limit](limits.md) is reached |
| `NoServiceError` | `ServiceError` | the service has no such method, or the script may not call it |
| `ServiceArgumentError` | `ServiceError` | your method refused its arguments |
| `UndefinedEntrypointError` | `SandboxError` | `run` found no such constant |
| `ExitError` | `SandboxError` | the script called `exit!`; `status` holds its status |
| `BytecodeError` | `SandboxError` | `preload(binary:)` could not load |
| `UnsupportedFlagError` | `SandboxError` | the guest binary lacks a flag you set |

## Raise from Services

What your service raises decides who sees it. The same goes for a mount's block
and a filesystem of your own:

| Your code raises | Then |
|---|---|
| a `StandardError` | the script sees it, and may rescue it |
| `Interrupt`, `exit`, `throw`, or a `Timeout` | the run ends, and `eval` raises it |

So to stop a run from another `Thread`, raise an exception that is no
`StandardError`. Otherwise a script waiting on a service could rescue it.

## Run a Process

`open` runs a script beside your code, as `Open3.popen3` runs a command. Use it to
[feed a script a stream](../../examples/vshell/), or to read its output as it comes:

```ruby
stdin, _, _, waiter = sandbox.open("-e", code, out: :capture, err: :capture)
stdin.write(csv)
stdin.close

status = waiter.value
status.exitstatus       # => 0
status.execution.stdout # => what the script printed
```

| Stream | Takes | Meaning |
|---|---|---|
| `in:` | `:pipe` or `:null` | you write it, or the script reads its end at once |
| `out:`, `err:` | `:pipe` or `:capture` | you read it, or find it on `status.execution` |

Close `stdin` when done, and read every output you pipe. Otherwise the script
waits until its `timeout`.

`waiter.value` answers a status even when the script raised: 1, with the message
on its stderr. A timeout or another trap raises there, as from `eval`.

Your services run on the waiter's `Thread`, so they do not see your
thread-local values. Pass those with `ctx.bind`. [Commands](commands.md) covers
running a compiled program.

## Rust SDK

`eval` and `run` answer an outer `Err` when the script never started, and keep the
script's own failure inside the `Execution`:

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
| `FrozenError` after the first run | `Sealed` |
| `SetupError` | `Setup` |

`Error` is non-exhaustive, so keep a wildcard arm. For a process, read
`ExitStatus::code`, since `ExitStatus::execution` carries an `exit!` as
`Err(Exit)`.
