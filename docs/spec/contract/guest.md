# Guest ABI

What a Guest of its own implements and calls to answer the host. The bundled
export macro writes the exports into the Guest's own crate. So registered here
is the trait it drives and what that expansion reaches.

## Includes

- `wasm/kobako-core/src/abi/downcall.rs`
- `wasm/kobako-core/src/abi/memory.rs`
- `wasm/kobako-core/src/guest.rs`
- `wasm/kobako-core/src/proxy.rs`

## `handle`

Handle one downcall: the entry its tag names, or unsupported for a tag the
Guest does not support.

```rust
pub fn handle<G: Guest>(request: &[u8]) -> Vec<u8> {}
```

## `return_reply`

Return an encoded Reply to the host. The address returned is a return area
holding the Reply's place and length. A Reply handed over as owned bytes is
kept as it is, not copied.

```rust
pub fn return_reply(reply: impl Into<Box<[u8]>>) -> u32 {}
```

## `run_ctors_once`

Run the Guest Binary's static constructors the first time an export other
than `cabi_realloc` is entered, and never again.

```rust
pub fn run_ctors_once() {}
```

## `enter_span`

Open a span of the guest's own, answering the id its exit names. None comes
back when the host serves no spans. The answer is the same whether the run is
recorded.

```rust
pub fn enter_span(label: &str) -> Option<u32> {}
```

## `exit_span`

Close the span an exit names. A span the host could not close leaves the
guest as it was.

```rust
pub fn exit_span(exit: SpanExit<'_>) {}
```

## `Guest`

A Guest Binary's invocation surface: the entry points the bundled macro's
downcall export handles.

```rust
pub trait Guest {}
```

## `Guest::eval`

Run one invocation of a script and answer with its Outcome.

```rust
pub trait Guest {
    fn eval(preamble: Preamble, source: &[u8]) -> Outcome<OkMessage>;
}
```

## `Guest::run`

Call the Entrypoint the host's Run names and answer with its Outcome.

```rust
pub trait Guest {
    fn run(preamble: Preamble, run: Run<'_>) -> Outcome<OkMessage>;
}
```

## `Guest::yield_to_block`

Re-enter the guest to run the block of the open Call `frame` names, answering with its Reply.

```rust
pub trait Guest {
    fn yield_to_block(_frame: u32, _args: &[u8]) -> YieldReply<OkMessage>;
}
```

## `Guest::compile`

Compile the Preamble's source Snippets without running them, answering their
bytecode. The default answers as unsupported.

```rust
pub trait Guest {
    fn compile(_preamble: Preamble) -> CompileReply;
}
```

## `Guest::main`

Run the guest as a process from the arguments WASI hands it. Its Outcome
carries the exit status on the ok arm. The default answers as unsupported.

```rust
pub trait Guest {
    fn main(_preamble: Preamble) -> Outcome<OkMessage>;
}
```

## `DispatchError`

Why a Call came back without a value. It names the Service's own Fault, a break,
a host that does not serve it, or an unfinished exchange.

```rust
pub enum DispatchError {}
```

## `ReplyValue`

The value a Call came back with, still codec-encoded. It is read where the host
wrote it and given back once dropped.

```rust
pub struct ReplyValue {}
```

## `realloc`

Hand the host room for a list it writes, as the Canonical ABI's `cabi_realloc`
asks. Requests and WASI 0.2 answers both land there. An empty list takes no
room, and the Guest Binary traps when it has no room left.

```rust
pub fn realloc(old_ptr: u32, old_len: u32, align: u32, new_len: u32) -> u32 {}
```

## `dealloc`

Give back room `realloc` took, once nothing reads it, as wit-bindgen's
`cabi_dealloc` does. A Canonical ABI callee owns the lists it is handed. An
empty list took no room, so nothing is given back for it.

```rust
pub unsafe fn dealloc(ptr: u32, size: u32, align: u32) {}
```
