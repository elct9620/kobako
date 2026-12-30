# Commands

A command is a finished program compiled to WebAssembly, in Rust, C, or another language.

A sandbox runs it in place of a script, under the same rules.

## Run a Program

Take an ordinary program, such as this word counter in Rust:

```rust
fn main() {
    let path = std::env::args().nth(1).expect("usage: wordcount FILE");
    let text = std::fs::read_to_string(&path).expect("cannot read the file");
    println!("{}", text.split_whitespace().count());
}
```

Compile it with `cargo build --release --target wasm32-wasip2`. Then load the file, and start it with `open`:

```ruby
reports = Kobako::Filesystem::Bind.new("reports")
sandbox = Kobako::Sandbox.new(wasm_path: "wordcount.wasm")
                         .mount("/data", reports, access: :read)

_, _, _, waiter = sandbox.open("/data/may.txt", in: :null, out: :capture, err: :capture)

waiter.value.exitstatus       # => 0
waiter.value.execution.stdout # => "3\n"
```

A program has no script to take, so `eval` and `run` raise `Kobako::SandboxError`. Piping its streams works as in [Run a Process](invocations.md#run-a-process).

## Give It Access

A program starts with nothing but its arguments:

| It uses | You give it with |
|---|---|
| files | [`mount`](mounts.md) |
| the network | [`egress`](network.md) |
| arguments | `open("a", "b")`; its own name is `kobako` |
| environment variables | nothing: there are none, so pass arguments |

It cannot call your services, and never sees a snippet. Those need kobako's [own interface](../wire/abi.md).

## Raise the Limits

The defaults suit a small script. A program often needs more:

```ruby
Kobako::Sandbox.new(
  wasm_path: "report.wasm",
  memory_limit: 64 << 20,  # 64 MiB; the default is 4 MiB
  profile: :permissive     # a clock that moves
)
```

By default the clock stands still. A sleep ends at once, and a program that waits by watching the clock runs until its `timeout`. Use `:permissive` for a program that needs the time.

[Resource Limits](limits.md) covers the rest.

## Read the Result

`waiter.value` answers how the program ended:

| The program | You get |
|---|---|
| ends normally | `exitstatus` 0 |
| exits with a status | that `exitstatus` |
| panics or crashes | `Kobako::TrapError` raised |
| reaches a limit | `Kobako::TimeoutError` or `Kobako::MemoryLimitError` raised |

What it printed is still there after an error, in `error.execution.stderr`.

A program from an older toolchain may turn every failing status into 1. If the exact number matters, print it instead.

## Rust SDK

`Sandbox::open` starts a program the same way:

```rust
let mut sandbox = Sandbox::new("wordcount.wasm", Options::default())?;
let reports = Filesystem::new(Bind::new("reports")?).expect("a Bind stands");
sandbox.mount("/data", reports, Access::Read)?;

let child = sandbox
    .open(["/data/may.txt"])
    .stdin(Stdio::Null)
    .stdout(Stdio::Capture)
    .stderr(Stdio::Capture)
    .spawn()?;
let status = child.wait()?;
println!("{:?}", status.code()); // Some(0)
```

`status.code()` is `None` when the program crashed or reached a limit; `status.execution()` then says why.
