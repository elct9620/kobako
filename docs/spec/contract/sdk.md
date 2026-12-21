# Rust SDK interface

What a Rust embedder builds a Sandbox with, and what it implements to be reached
from the guest. It also covers what the embedder reads off a finished
invocation. The Ruby frontend
answers the same behaviors; this registers the shape the Rust caller writes for
them.

## Includes

- `crates/kobako/src/error.rs`
- `crates/kobako/src/execution.rs`
- `crates/kobako/src/extension.rs`
- `crates/kobako/src/handles.rs`
- `crates/kobako/src/msgpack/arguments.rs`
- `crates/kobako/src/msgpack/execution.rs`
- `crates/kobako/src/msgpack/handles.rs`
- `crates/kobako/src/msgpack/payload.rs`
- `crates/kobako/src/msgpack/process.rs`
- `crates/kobako/src/msgpack/receiver.rs`
- `crates/kobako/src/msgpack/value.rs`
- `crates/kobako/src/msgpack/yielder.rs`
- `crates/kobako/src/payload.rs`
- `crates/kobako/src/receiver.rs`
- `crates/kobako/src/sandbox.rs`
- `crates/kobako/src/sandbox/context.rs`
- `crates/kobako/src/sandbox/options.rs`
- `crates/kobako/src/sandbox/process.rs`
- `crates/kobako/src/yielder.rs`

## `Execution::payload`

The invocation's result, still in the payload codec's bytes.

```rust
impl Execution {
    pub fn payload(&self) -> Result<&[u8], &Error> {}
}
```

## `Execution::stdout`

What the guest wrote to its first descriptor, or nothing for one the Host App piped.

```rust
impl Execution {
    pub fn stdout(&self) -> &[u8] {}
}
```

## `Execution::usage`

What the invocation consumed.

```rust
impl Execution {
    pub fn usage(&self) -> Usage {}
}
```

## `Execution::events`

The events a sampled run recorded, or none for a run left out of the sample.

```rust
impl Execution {
    pub fn events(&self) -> Option<&[Event]> {}
}
```

## `Execution::dropped_events`

How many events a sampled run could not keep.

```rust
impl Execution {
    pub fn dropped_events(&self) -> Option<usize> {}
}
```

## `Execution::started_at`

The wall-clock time a sampled run's event times count from.

```rust
impl Execution {
    pub fn started_at(&self) -> Option<SystemTime> {}
}
```

## `Execution::verb`

The verb that ran the invocation.

```rust
impl Execution {
    pub fn verb(&self) -> Verb {}
}
```

## `Verb`

The `Sandbox` method that starts an invocation; a new one may join.

```rust
pub enum Verb {}
```

## `Handles`

The invocation's Handle table as a Receiver sees it, handed to every dispatch
alongside the call.

```rust
pub struct Handles {}
```

## `Handles::alloc`

Bind a host object into the invocation's table and return the id that stands
for it on the wire.

```rust
impl<'a> Handles<'a> {
    pub fn alloc(&self, object: Arc<dyn Receiver>) -> Result<u32, HandleExhaustedError> {}
}
```

## `HandleExhaustedError`

Why `Handles::alloc` bound nothing: the invocation's table holds all it may. It
converts into the `Fault` a Receiver answers and the `Error` a run fails with.

```rust
pub struct HandleExhaustedError {}
```

## `Handles::resolve`

Recover the live host object a Handle id stands for.

```rust
impl<'a> Handles<'a> {
    pub fn resolve(&self, id: u32) -> Option<Arc<dyn Receiver>> {}
}
```

## `Context`

What an override closure receives to shape one invocation: it overrides what a
path resolves to, for that invocation alone.

```rust
pub struct Context<'a> {}
```

## `ArgumentKind`

Which mistake an embedder made when a call refuses what it was given before
any run. An embedder matches it to tell one mistake from another.

```rust
pub enum ArgumentKind {}
```

## `YieldError`

How a yield into the guest block ended short of a value. A Receiver matches it
to recover, or hands it up to stop.

```rust
pub enum YieldError {}
```

## `Sandbox`

One Sandbox: the Guest Binary it loads and the registrations every invocation
starts from.

```rust
pub struct Sandbox {}
```

## `Sandbox::new`

Load a Guest Binary into the bundled engine under the given caps.

```rust
impl Sandbox {
    pub fn new(wasm_path: impl AsRef<Path>, options: Options) -> Result<Self, Error> {}
}
```

## `Sandbox::with_runtime`

Build a Sandbox over an engine the caller brings, refusing one that declares
less isolation than the floor asked for.

```rust
impl Sandbox {
    pub fn with_runtime(runtime: impl Runtime + Send + Sync + 'static, profile: Profile) -> Result<Self, Error> {}
}
```

## `Sandbox::bind`

Bind a Service at a constant path for every invocation.

```rust
impl Sandbox {
    pub fn bind(&mut self, path: &str, object: Arc<dyn Receiver>) -> Result<(), Error> {}
}
```

## `Sandbox::bind_fillable`

Reserve a constant path that each invocation fills through its Context.

```rust
impl Sandbox {
    pub fn bind_fillable(&mut self, path: &str) -> Result<(), Error> {}
}
```

## `Sandbox::mount`

Mount a Filesystem at a guest path for every invocation, with one access.

```rust
impl Sandbox {
    pub fn mount(
        &mut self,
        at: &str,
        filesystem: Arc<Filesystem>,
        access: Access,
    ) -> Result<(), Error> {}
}
```

## `Sandbox::mount_with_policy`

Mount a Filesystem whose policy decides each open and each change.

```rust
impl Sandbox {
    pub fn mount_with_policy(
        &mut self,
        at: &str,
        filesystem: Arc<Filesystem>,
        access: Access,
        policy: Arc<dyn for<'a> Policy<MountRequest<'a>>>,
    ) -> Result<(), Error> {}
}
```

## `Sandbox::egress`

Give the guest a named egress entry, its endpoints read for each invocation.

```rust
impl Sandbox {
    pub fn egress(&mut self, name: &str, entry: Arc<dyn egress::Entry>) -> Result<(), Error> {}
}
```

## `Sandbox::egress_with`

Give the guest a named entry a builder writes alone.

```rust
impl Sandbox {
    pub fn egress_with(&mut self, name: &str, build: impl FnOnce(&mut egress::Builder)) -> Result<(), Error> {}
}
```

## `Sandbox::install`

Compose an Extension into the Sandbox.

```rust
impl Sandbox {
    pub fn install(&mut self, extension: Arc<dyn Extension>) -> Result<(), Error> {}
}
```

## `Sandbox::preload`

Register a source Snippet every invocation replays.

```rust
impl Sandbox {
    pub fn preload(&mut self, name: &str, source: &str) -> Result<(), Error> {}
}
```

## `Sandbox::preload_binary`

Register a bytecode Snippet every invocation replays.

```rust
impl Sandbox {
    pub fn preload_binary(&mut self, bytecode: impl Into<Vec<u8>>) -> Result<(), Error> {}
}
```

## `Sandbox::flag`

Set a critical Flag every invocation carries.

```rust
impl Sandbox {
    pub fn flag(&mut self, name: &str, value: &str) -> Result<(), Error> {}
}
```

## `Sandbox::flag_advisory`

Set a Flag every invocation carries, which a Guest Binary may skip.

```rust
impl Sandbox {
    pub fn flag_advisory(&mut self, name: &str, value: &str) -> Result<(), Error> {}
}
```

## `Sandbox::eval`

Run a script as one invocation.

```rust
impl Sandbox {
    pub fn eval(&self, source: &str) -> Result<Execution, Error> {}
}
```

## `Sandbox::eval_with`

Run a script as one invocation, shaped first through its Context.

```rust
impl Sandbox {
    pub fn eval_with<F>(&self, source: &str, overrides: F) -> Result<Execution, Error> {}
}
```

## `Sandbox::run`

Call an Entrypoint as one invocation.

```rust
impl Sandbox {
    pub fn run(&self, target: &str, payload: RunPayload<'_>) -> Result<Execution, Error> {}
}
```

## `Sandbox::run_with`

Call an Entrypoint as one invocation, shaped first through its Context.

```rust
impl Sandbox {
    pub fn run_with<F>(&self, target: &str, payload: RunPayload<'_>, overrides: F) -> Result<Execution, Error> {}
}
```

## `Options`

The caps and the isolation floor a Sandbox is built under.

```rust
pub struct Options {}
```

## `Context::bind`

Bind a Service at a path for this invocation alone.

```rust
impl Context<'_> {
    pub fn bind(&mut self, path: &str, object: Arc<dyn Receiver>) -> Result<(), Error> {}
}
```

## `Context::egress`

Replace a named egress entry for this invocation alone. It may reach more than
the Sandbox's own.

```rust
impl Context<'_> {
    pub fn egress(&mut self, name: &str, entry: Arc<dyn Entry>) -> Result<(), Error> {}
}
```

## `Context::egress_with`

Replace a named egress entry for this invocation alone with one a builder
writes alone.

```rust
impl Context<'_> {
    pub fn egress_with(&mut self, name: &str, build: impl FnOnce(&mut Builder)) -> Result<(), Error> {}
}
```

## `Context::mount`

Replace a mounted Filesystem for this invocation alone.

```rust
impl Context<'_> {
    pub fn mount(
        &mut self,
        at: &str,
        filesystem: Arc<Filesystem>,
        access: Access,
    ) -> Result<(), Error> {}
}
```

## `Context::mount_with_policy`

Replace a mounted Filesystem for this invocation, under a policy of its own.

```rust
impl Context<'_> {
    pub fn mount_with_policy(
        &mut self,
        at: &str,
        filesystem: Arc<Filesystem>,
        access: Access,
        policy: Arc<dyn for<'a> Policy<MountRequest<'a>>>,
    ) -> Result<(), Error> {}
}
```

## `RunPayload`

The arguments one `run` carries, in the payload codec's bytes.

```rust
pub struct RunPayload {}
```

## `RunPayload::from_bytes`

A payload that is already complete, owned or borrowed. It is copied once into
the message that carries it.

```rust
impl<'a> RunPayload<'a> {
    pub fn from_bytes(bytes: impl Into<Cow<'a, [u8]>>) -> Self {}
}
```

## `RunPayload::from_fn`

A payload finished once the invocation's Handle table exists, so it can carry
host objects. The builder writes it after what the message it is handed holds,
then returns that message.

```rust
impl<'a> RunPayload<'a> {
    pub fn from_fn(build: impl FnOnce(&Handles<'_>, Vec<u8>) -> Result<Vec<u8>, Error> + 'a) -> Self {}
}
```

## `Execution`

One finished invocation: its result, its captured output, and what it used.

```rust
pub struct Execution {}
```

## `Execution::resolve`

Recover the host object a Handle in the result stands for.

```rust
impl Execution {
    pub fn resolve(&self, id: u32) -> Option<Arc<dyn Receiver>> {}
}
```

## `Execution::stderr`

What the guest wrote to its second descriptor, or nothing for one the Host App piped.

```rust
impl Execution {
    pub fn stderr(&self) -> &[u8] {}
}
```

## `Execution::stdout_truncated`

Whether the stdout cap clipped the output.

```rust
impl Execution {
    pub fn stdout_truncated(&self) -> bool {}
}
```

## `Execution::stderr_truncated`

Whether the stderr cap clipped the output.

```rust
impl Execution {
    pub fn stderr_truncated(&self) -> bool {}
}
```

## `Error`

Why an invocation or a setup step failed, one variant per error class the Ruby
frontend raises.

```rust
pub enum Error {}
```

## `Failure`

One record of a failed invocation: what failed, where in the script, and any
correction it offers.

```rust
pub struct Failure {}
```

## `Error::invalid_result`

The failure a host's own Codec reports for a result it cannot read. The Codec's
account stays apart from the message.

```rust
impl Error {
    pub fn invalid_result(diagnostic: impl Display) -> Self {}
}
```

## `Error::unknown_handle`

The failure a host's own Codec reports for a result naming a Handle the
invocation never issued.

```rust
impl Error {
    pub fn unknown_handle(id: u32) -> Self {}
}
```

## `Receiver`

A host object the guest reaches through a Service path or a Handle.

```rust
pub trait Receiver {}
```

## `Receiver::call`

Answer one method call from the guest, with the block that rode along. The
answer is the message its value was written into, so it is sent uncopied.

```rust
pub trait Receiver {
    fn call(&self, method: &str, payload: &[u8], block: Option<&mut Yielder<'_>>, handles: &Handles<'_>) -> Result<OkMessage, Fault>;
}
```

## `Receiver::responds_to_guest`

Whether the guest may call the method at all.

```rust
pub trait Receiver {
    fn responds_to_guest(&self, method: &str) -> bool;
}
```

## `Yielder`

The block that rode along with a Call, which a Receiver calls back into.

```rust
pub struct Yielder<'y> {}
```

## `Yielder::call_payload`

Call the block that rode along with a Call once and return its value, in the
payload codec's bytes. The value is read where the answer arrived.

```rust
impl<'y> Yielder<'y> {
    pub fn call_payload(&mut self, args: &[u8]) -> Result<OkValue, YieldError> {}
}
```

## `DetachedHandles`

A Handle table with no invocation behind it. It lets a Receiver written outside
this crate be called on its own.

```rust
pub struct DetachedHandles {}
```

## `DetachedHandles::new`

An empty table.

```rust
impl DetachedHandles {
    pub fn new() -> Self {}
}
```

## `DetachedHandles::as_handles`

The table as the Handles a Receiver takes.

```rust
impl DetachedHandles {
    pub fn as_handles(&self) -> Handles<'_> {}
}
```

## `Extension`

A guest idiom paired with an optional Backend, installed into a Sandbox as one
unit.

```rust
pub trait Extension {}
```

## `Extension::name`

The name other Extensions depend on this one by.

```rust
pub trait Extension {
    fn name(&self) -> &str;
}
```

## `Extension::source`

The guest idiom the Extension installs.

```rust
pub trait Extension {
    fn source(&self) -> &str;
}
```

## `Extension::depends_on`

The Extensions that must be installed alongside this one.

```rust
pub trait Extension {
    fn depends_on(&self) -> &[&str];
}
```

## `Extension::backend`

The Backend the Extension binds, if it has one.

```rust
pub trait Extension {
    fn backend(&self) -> Option<Backend>;
}
```

## `Backend`

The host side of an Extension: the path it binds at and how its object is
sourced.

```rust
pub struct Backend {}
```

## `Lifetime`

How long a Backend's object lives: once, per invocation, or filled through the
Context.

```rust
pub enum Lifetime {}
```

## `Value`

One MessagePack value, restricted to the types the wire carries.

```rust
pub enum Value {}
```

## `Arguments::new`

A Run's or a Call's positional and keyword arguments, kept apart.

```rust
impl Arguments {
    pub fn new(args: Vec<Value>, kwargs: Vec<(String, Value)>) -> Self {}
}
```

## `ValueReceiver`

A Receiver that speaks MessagePack values rather than bytes.

```rust
pub trait ValueReceiver {}
```

## `ValueReceiver::call`

Answer one method call from the guest with decoded arguments.

```rust
pub trait ValueReceiver {
    fn call(&self, method: &str, args: &[Value], kwargs: &[(String, Value)], block: Option<&mut Yielder<'_>>, handles: &Handles<'_>) -> Result<Value, Fault>;
}
```

## `ValueReceiver::responds_to_guest`

Whether the guest may call the method at all.

```rust
pub trait ValueReceiver {
    fn responds_to_guest(&self, method: &str) -> bool;
}
```

## `ValueReceiver::into_receiver`

Wrap the object as a byte-level Receiver a Sandbox binds.

```rust
pub trait ValueReceiver {
    fn into_receiver(self) -> Arc<IntoReceiver<Self>>;
}
```

## `IntoReceiver`

A ValueReceiver standing as a byte-level Receiver.

```rust
pub struct IntoReceiver {}
```

## `RunArg`

One MessagePack argument to `run`: a value, or a host object passed as a Handle.

```rust
pub enum RunArg {}
```

## `RunPayload::from_values`

A payload built from MessagePack arguments.

```rust
impl RunPayload<'_> {
    pub fn from_values(args: Vec<RunArg>, kwargs: Vec<(String, RunArg)>) -> Self {}
}
```

## `Execution::value`

The invocation's result as a MessagePack value.

```rust
impl Execution {
    pub fn value(&self) -> Result<Value, Error> {}
}
```

## `Execution::resolve_as`

Recover the ValueReceiver a Handle in the result stands for, as the type that
was bound.

```rust
impl Execution {
    pub fn resolve_as<V: ValueReceiver>(&self, id: u32) -> Option<Arc<V>> {}
}
```

## `Handles::resolve_as`

Recover the ValueReceiver a Handle id stands for, as the type that was bound.

```rust
impl Handles<'_> {
    pub fn resolve_as<V: ValueReceiver>(&self, id: u32) -> Option<Arc<V>> {}
}
```

## `Yielder::call_values`

Call the block once with MessagePack arguments and return its value.

```rust
impl Yielder<'_> {
    pub fn call_values(&mut self, args: &[Value]) -> Result<Value, YieldError> {}
}
```

## `Sandbox::open`

Build a process running the guest from its arguments, as `std::process::Command` builds a command.

```rust
impl Sandbox {
    pub fn open<I, S>(&self, argv: I) -> Command<'_> {}
}
```

## `Command`

A process to start from a Sandbox, each stream piped until set otherwise.

```rust
pub struct Command<'a> {}
```

## `Command::stdin`

Where the process's standard input comes from.

```rust
impl<'a> Command<'a> {
    pub fn stdin(self, stdio: Stdio) -> Self {}
}
```

## `Command::stdout`

Where the process's standard output goes.

```rust
impl<'a> Command<'a> {
    pub fn stdout(self, stdio: Stdio) -> Self {}
}
```

## `Command::stderr`

Where the process's standard error goes.

```rust
impl<'a> Command<'a> {
    pub fn stderr(self, stdio: Stdio) -> Self {}
}
```

## `Command::overrides`

Shape the process's run through its Context, as `eval_with` does.

```rust
impl<'a> Command<'a> {
    pub fn overrides<F>(self, overrides: F) -> Self {}
}
```

## `Command::spawn`

Start the process on a thread of its own.

```rust
impl<'a> Command<'a> {
    pub fn spawn(self) -> Result<Child, Error> {}
}
```

## `Stdio`

Where one standard stream of a process goes, as `std::process::Stdio` sets one: a pipe, the capture, or nothing.

```rust
pub enum Stdio {}
```

## `Child`

A running process and the caller's end of each piped stream.

```rust
pub struct Child {
    pub stdin: Option<PipeWriter>,
    pub stdout: Option<PipeReader>,
    pub stderr: Option<PipeReader>,
}
```

## `Child::kill`

Stop a process the caller gave up.

```rust
impl Child {
    pub fn kill(&self) {}
}
```

## `Child::wait`

Close the standard input and wait for the process to end.

```rust
impl Child {
    pub fn wait(self) -> Result<ExitStatus, Error> {}
}
```

## `ExitStatus`

How a process ended.

```rust
pub struct ExitStatus {}
```

## `ExitStatus::execution`

The record of the process's run.

```rust
impl ExitStatus {
    pub fn execution(&self) -> &Execution {}
}
```

## `ExitStatus::code`

The status the script ended with, or none for a run that trapped, panicked, or was killed.

```rust
impl ExitStatus {
    pub fn code(&self) -> Option<i32> {}
}
```

## `ExitStatus::success`

Whether the script ended with status 0.

```rust
impl ExitStatus {
    pub fn success(&self) -> bool {}
}
```
