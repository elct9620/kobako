# mruby Guest seams

What a third party reaches when it builds its own mruby Guest. It can write an
invocation flow in place of the bundled one and supply a Codec in place of
MessagePack. It can also build a capability gem whose methods reach the host.

## Includes

- `wasm/kobako-mruby/src/call.rs`
- `wasm/kobako-mruby/src/codec.rs`
- `wasm/kobako-mruby/src/lib.rs`
- `wasm/kobako-mruby/src/msgpack.rs`
- `wasm/kobako-mruby/src/runtime.rs`
- `wasm/kobako-mruby/src/runtime/bindings.rs`
- `wasm/kobako-mruby/src/runtime/values.rs`

## `Kobako`

The handle to the class registrations that an invocation flow and a Codec both
work through.

```rust
pub struct Kobako {}
```

## `Kobako::init`

Install kobako's own classes on a booted VM, then the gems the Guest composes.
Return the registrations of kobako's classes.

```rust
impl Kobako {
    pub fn init<G: crate::MrbGuest>(mrb: &Mrb) -> Result<Self, beni::Error> {}
}
```

## `Kobako::from_mrb_unchecked`

Recover the registrations from a VM, which the caller guarantees `Kobako::init`
already prepared.

```rust
impl Kobako {
    pub unsafe fn from_mrb_unchecked(mrb: &Mrb) -> Self {}
}
```

## `Kobako::install_bindings`

Make each bound Service path reachable as a constant in guest code.

```rust
impl Kobako {
    pub fn install_bindings(&self, paths: &[String]) -> Result<(), InstallError> {}
}
```

## `InstallError`

Why a bound Service path could not be installed.

```rust
pub enum InstallError {}
```

## `Kobako::transport_error`

The wire-level failure a guest method's body hands back, raised at the guest
call site.

```rust
impl Kobako {
    pub fn transport_error(&self, msg: &str) -> beni::Error {}
}
```

## `Kobako::exc_backtrace`

The backtrace a guest exception carries, as its lines.

```rust
impl Kobako {
    pub fn exc_backtrace(&self, exc_val: Value) -> Vec<String> {}
}
```

## `Kobako::top_level_constants`

The names defined at the top level of guest code.

```rust
impl Kobako {
    pub fn top_level_constants(&self) -> Vec<String> {}
}
```

## `Kobako::handle_id_of`

Read the id a guest Handle stands for.

```rust
impl Kobako {
    pub fn handle_id_of(&self, handle_val: Value) -> u32 {}
}
```

## `Kobako::mint_handle`

Build the guest Handle that stands for an id.

```rust
impl Kobako {
    pub fn mint_handle(&self, id: u32) -> Value {}
}
```

## `PayloadCodec`

The Codec a Guest names for every payload an Envelope carries. Those payloads
are the Outcome, a Call and its Reply, a Run, and a Yield.

```rust
pub trait PayloadCodec {}
```

## `PayloadCodec::encode_value`

Write a value for the Outcome's ok arm and a Yield Reply's body, after the bytes
the message already holds. Every Codec owes it.

```rust
pub trait PayloadCodec {
    fn encode_value(kobako: &Kobako, value: beni::Value, message: Vec<u8>) -> Result<Vec<u8>, CodecError>;
}
```

## `PayloadCodec::encode_call_arguments`

Write a Call's positional and keyword arguments, apart, after the bytes the
message already holds.

```rust
pub trait PayloadCodec {
    fn encode_call_arguments(kobako: &Kobako, rest: &[beni::Value], kwargs: beni::RHash, message: Vec<u8>) -> Result<Vec<u8>, CodecError>;
}
```

## `PayloadCodec::decode_reply_value`

Read the ok body of a Call's Reply.

```rust
pub trait PayloadCodec {
    fn decode_reply_value(kobako: &Kobako, bytes: &[u8]) -> Result<beni::Value, CodecError>;
}
```

## `PayloadCodec::decode_run_arguments`

Read the arguments a Run calls its Entrypoint with.

```rust
pub trait PayloadCodec {
    fn decode_run_arguments(kobako: &Kobako, bytes: &[u8]) -> Result<Arguments, CodecError>;
}
```

## `PayloadCodec::decode_yield_arguments`

Read a Yield's arguments, a plain list.

```rust
pub trait PayloadCodec {
    fn decode_yield_arguments(kobako: &Kobako, bytes: &[u8]) -> Result<Vec<beni::Value>, CodecError>;
}
```

## `Arguments`

A Run's positional and keyword arguments, kept apart, as the Entrypoint is called
with them.

```rust
pub struct Arguments {}
```

## `CodecError`

Why a Codec could not do its part. Causes: a value with no form, bytes it cannot
read, or a position it does not serve. One mruby raised is kept as it was.

```rust
pub enum CodecError {}
```

## `CodecError::unrepresentable`

Refuse a guest value the Codec has no form for.

```rust
impl CodecError {
    pub fn unrepresentable(kobako: &Kobako, value: beni::Value) -> Self {}
}
```

## `dispatch`

Send a Call to the host and wait for its Reply. Keep the method's block
reachable by the host's yields while the Call is out.

```rust
pub fn dispatch(message: CallMessage, block: Option<Proc>) -> Result<ReplyValue, DispatchError> {}
```

## `MrbGuest`

An mruby Guest of its own. It names its Codec and gem set, and keeps or replaces
the bundled invocation flows.

```rust
pub trait MrbGuest {}
```

## `MrbGuest::init_gems`

Install the gems the Guest's scripts may reach on a freshly booted VM.

```rust
pub trait MrbGuest {
    fn init_gems(mrb: &Mrb) -> Result<(), Error>;
}
```

## `MrbGuest::apply_flag`

Apply one of the host's flags to an invocation's VM, answering whether the Guest
recognises it.

```rust
pub trait MrbGuest {
    fn apply_flag(_mrb: &Mrb, _flag: &Flag) -> Result<bool, Error>;
}
```

## `MrbGuest::eval`

The flow that runs one invocation of a script and answers with its Outcome.

```rust
pub trait MrbGuest {
    fn eval(preamble: Preamble, source: &[u8]) -> Outcome<OkMessage>;
}
```

## `MrbGuest::run`

The flow that calls the Entrypoint the host's Run names and answers with its Outcome.

```rust
pub trait MrbGuest {
    fn run(preamble: Preamble, run: Run<'_>) -> Outcome<OkMessage>;
}
```

## `MrbGuest::main`

The flow that runs the guest as a process from its WASI arguments and answers with its exit status.

```rust
pub trait MrbGuest {
    fn main(preamble: Preamble) -> Outcome<OkMessage>;
}
```

## `MrbGuest::yield_to_block`

The flow that re-enters the guest to run the block of the open Call `frame` names.

```rust
pub trait MrbGuest {
    fn yield_to_block(frame: u32, args: &[u8]) -> YieldReply<OkMessage>;
}
```

## `MrbGuest::compile`

The flow that compiles the source snippets under the flags a replay applies,
without running them.

```rust
pub trait MrbGuest {
    fn compile(preamble: Preamble) -> CompileReply;
}
```

## `MrbGuest::bake_boot`

Boot the VM and install the gem set once at build time, so each invocation
starts from that state.

```rust
pub trait MrbGuest {
    fn bake_boot();
}
```

## `MsgpackCodec`

The MessagePack Codec the bundled Guest Binary names.

```rust
pub struct MsgpackCodec {}
```

## `Kobako::mrb`

The VM the registrations belong to, for a Codec to work through.

```rust
impl Kobako {
    pub fn mrb(&self) -> &Mrb {}
}
```

## `Kobako::is_handle`

Whether a guest value is a Handle the decoder minted, asked before a Codec
reads an id from it.

```rust
impl Kobako {
    pub fn is_handle(&self, val: Value) -> bool {}
}
```
