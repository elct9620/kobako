# Commands

A command is a WebAssembly program with an entry of its own, such as a Rust `main`
compiled for `wasm32-wasip2`. A sandbox runs one in place of the bundled guest, under
the same mounts, egress entries, and caps.

```ruby
sandbox = Kobako::Sandbox.new(wasm_path: "wordcount.wasm")
                         .mount("/data", Kobako::Filesystem::Bind.new("reports"), access: :read)
_, _, _, waiter = sandbox.open("/data/may.txt", in: :null, out: :capture, err: :capture)
waiter.value.exitstatus       # => 0
waiter.value.execution.stdout # => what the program printed
```

## Accepted Programs

The sandbox picks the entry from what the binary exports.

| The binary | Runs by |
|---|---|
| a component exporting `wasi:cli/run` | `#open` |
| a preview1 module exporting `_start` | `#open` |
| any of these that also exports the ABI's downcall | the downcall, as the bundled guest does |

`#eval` and `#run` hand a guest a script or an entrypoint, which a command has none
of. Each raises `SandboxError` and never starts it.

## Program Surroundings

A command meets the host through WASI, so what you configure on the sandbox reaches it
as any program expects.

| It reads | From |
|---|---|
| arguments | `kobako` as the program name, then the words given to `#open` |
| standard streams | the pipes and captures of [Run a Process](invocations.md#run-a-process) |
| files | the sandbox's mounts |
| sockets | the sandbox's egress entries |
| environment variables | none |

### Kobako Interface

Services, snippets, and flags belong to kobako's own interface, so a command meets them
only by importing it. [`wire/abi.md`](../wire/abi.md) defines that interface.

| You configure | A command without the import |
|---|---|
| a service | never calls it |
| a snippet or an advisory flag | never sees it |
| a critical flag | is refused with `UnsupportedFlagError` before it starts |

A service call needs `upcall`, while a snippet and a flag arrive through `preamble`.

## Exit Status

`waiter.value.exitstatus` is the status the program ends with, and a trap raises as it
does for a script.

| The program | Ends with |
|---|---|
| returns from its entry | 0, or 1 for a failure |
| exits through `wasi:cli/exit`'s `exit-with-code` | that status |
| exits through `exit`, or preview1's `proc_exit` | 0, or 1 for any other status |
| traps, as a Rust panic does | `TrapError` from `waiter.value` |

Many toolchains still build the third row, so `std::process::exit(7)` in Rust may
arrive as 1. Write a finer result to the standard output.

## Command Limits

The defaults fit a small script, and a compiled program may need more.

| Setting | Adjust it when |
|---|---|
| `memory_limit:` | the program carries a runtime; CRuby grows about 28 MiB |
| `profile: :permissive` | the program sleeps or reads the clock |

The hermetic clock never moves, so a sleep there ends at once. A program that watches
the clock to sleep, as CRuby does, spins until `timeout` instead.
[Resource Limits](limits.md) covers every cap.

## Rust SDK

`Sandbox::open` runs a command the same way, and `ExitStatus::code` reads its status.

```rust
let sandbox = Sandbox::new("wordcount.wasm", Options::default())?;
let child = sandbox
    .open(["/data/may.txt"])
    .stdin(Stdio::Null)
    .stdout(Stdio::Capture)
    .stderr(Stdio::Capture)
    .spawn()?;
let status = child.wait()?;
println!("{:?}", status.code());
```

A command writes no payload, so `ExitStatus::execution` carries every status it ends
with as `Err(Exit)`.
