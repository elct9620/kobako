# Customization

kobako is assembled from parts, and each assembly point is a named interface someone
outside this repository can implement. This document names each one and what kobako
promises in return. What implementing a trait obliges is in that trait's rustdoc.

| Document | Covers |
|---|---|
| [`variants.md`](variants.md) | the prebuilt artifacts **we ship** |
| this document | the interfaces **a third party replaces** |
| [`assembly-levels.md`](assembly-levels.md) | which interfaces your starting point meets |

A variant is something to download; a customization point is something to
implement. Read the assembly levels first, so you never implement a seam your
starting point already fixed.

## Commitment Grades

Public names declared here are graded commitments, not guidance. A grade says what
kobako owes you, and it is set by what you do with the name.

| Grade | What you do with it | What kobako promises |
|---|---|---|
| **stable** | write it in your own signatures | no change without the owning crate's version increment |
| **append-only** | match, implement, or read a set | the set only gains members |
| **exhaustive** | match a set completely | a new member breaks your match on purpose |
| **replaceable** | write your own in kobako's place | the documented obligations are all you owe |
| **experimental** | build on it at your own risk | nothing; it may change in any release |

An append-only enum carries `#[non_exhaustive]`, and a new trait method carries a
default unless it keeps a guarantee no default can. An exhaustive set has neither, so
there is no wildcard to fall into. kobako swapping its own replaceable implementation
is not a break.

Source compatibility is the owning crate's semantic version; wire compatibility is
the ABI version. A rename moves no byte, and a wire change need not touch a name.
Both govern only the fixed pillar, where the shape of the name *is* the wire.

### Graded Structs

A struct is graded by whether its fields can grow:

| Its public fields | Mark | Grade | You build it with |
|---|---|---|---|
| can grow | `#[non_exhaustive]` | append-only | a constructor it offers, then each field |
| fixed by what it models | none | stable · exhaustive | a struct literal |
| none | none | stable | nothing; you pass on what kobako made |

`Iattr::for_size` and `Kiocb::new` are such constructors. `DirEmit` and `Failure` offer
none, so you only read what kobako hands you.

## Replaceable Points

Each row is one seam a third party can fill, with the endpoint it sits on.

| Point | Interface | Endpoint | Grade |
|---|---|---|---|
| Payload codec | `MrbGuest::Codec: PayloadCodec` | guest | replaceable · methods append-only |
| Payload codec | the byte-level payload surface, `msgpack` feature off | Rust SDK | stable |
| Capability set | `MrbGuest::init_gems` | guest | replaceable |
| Flags | `MrbGuest::apply_flag` | guest | replaceable |
| Invocation flow | a `Guest` method implemented rather than forwarded | guest | replaceable · methods append-only |
| The whole guest | `impl kobako_core::Guest` + `export_guest!` | guest | replaceable · methods append-only |
| Wasm engine | `impl Runtime` + `GuestInstance`, handed to `Sandbox::with_runtime` | Rust SDK | experimental |
| Wasm engine | `impl Runtime` + `DispatchHandler` + `Yielder` | a frontend of your own | experimental |
| Filesystem | `impl FileSystemType` + `InodeOperations` + `FileOperations` + `DentryOperations`, behind a mount | Rust SDK | replaceable · methods append-only |
| Host sleep, for a lock or for I/O | `impl Parker`, handed once to `sched::register_parker` | a frontend of your own | experimental |
| Egress policy | `impl Policy<Name>`, `Policy<Connection>`, or `Policy<Request>`, handed to an `egress::Builder` | Rust SDK | replaceable |
| Header rewrite | `impl HeaderRewrite`, handed to `Builder::rewrite` | Rust SDK | replaceable |
| Credential | `impl Credential`, or `egress::replace` with a source, handed to `Builder::credential` | Rust SDK | replaceable |
| Network stack | `impl Stack`, handed to `Options::stack` or `kobako_wasmtime::Config::stack` | Rust SDK | replaceable · methods append-only |
| Resolver | `impl Resolver`, handed to `Options::resolver` or `kobako_wasmtime::Config::resolver` | Rust SDK | replaceable · methods append-only |
| The network, for a test | `Mock`, handed as both of the above; `Kobako::Network::Mock` as `Sandbox.new(network:)` | Rust SDK, Ruby gem | replaceable |
| Run trace | an object answering `emit(execution, error)`, handed to `Kobako.subscribe` or `Sandbox.new(subscribers:)`; `Kobako::OpenTelemetry::Subscriber` is kobako's own | Ruby gem | replaceable |
| security module | `impl SecurityOperations`, handed to `kobako_wasmtime::Config::security` | Rust SDK | replaceable · methods append-only |

A Wasm engine, Wasm driver, or frontend of your own stays experimental while kobako builds its own WASI host layer, which reshapes everything beneath `Runtime`.

### Graded Names

The types those seams carry, by grade:

| Grade | Names |
|---|---|
| **stable** | `export_guest!` · `kobako_core::proxy::{dispatch, enter_span, exit_span, ReplyValue}` · `kobako_core::abi::*` · `kobako_mruby::{Kobako, dispatch, MsgpackCodec}` · `kobako_codec::msgpack::{Encode, Decode, to_vec, from_slice, cautious, Encoder, Decoder, Visitor, SeqAccess, MapAccess, MAX_NESTING_DEPTH}` · `kobako::{Sandbox, Execution, Context, Handles, RunPayload, Yielder, HandleExhaustedError, Command, Child, ExitStatus}` · `kobako::extension::ProviderFn` · `kobako::handles::DetachedHandles` · `kobako::msgpack::IntoReceiver` · `kobako_wasmtime::Driver` |
| **stable** | `kobako_runtime::{Tmpfs, Bind, Overlay}` · `kobako_runtime::filesystem::{Filesystem, Rdir}` · `kobako_runtime::vfs::{Dentry, DirContext, FMode, Identity, Inode, Mask, PollMask, SuperBlock, VfsMount, dir_emit_dots, generic_file_llseek, generic_read_dir, generic_write_sync, fileid_to_ino, get_anon_bdev, NAME_MAX}` · `kobako_runtime::cred::Cred` · `kobako_runtime::security::FileSecurity` · `kobako_runtime::wait::{WaitQueueHead, PollTable, poll_wait}` |
| **stable** | `kobako_runtime::egress::{Secret, EntryError, CredentialUnavailable, Refused, Builder, replace}` · `kobako_runtime::net::{Stack, Resolver, Resolving, HostInet, OpenConnections, process_connections}` |
| **stable · exhaustive** | `kobako_mruby::Arguments` · `kobako_runtime::{Profile, Access}` · `kobako_runtime::vfs::{Lookup, SetTime, Whence}` · `kobako_runtime::security::SecurityPath` · `kobako::{Backend, Lifetime, msgpack::{RunArg, Value, Arguments}}` · `kobako_runtime::egress::{Action, HeaderEdit}` |
| **append-only** | `kobako_core::DispatchError` · `kobako_mruby::{CodecError, InstallError}` · `kobako_runtime::limits::Limits` · `kobako_runtime::{SetupError, Policy, MountRequest, FileType, Errno, SeedError, Usage, Delays, Delay, Kstat, DirEntry}` · `kobako::Errno` · `kobako_runtime::filesystem::{RenameFlag, Finish}` · `kobako_runtime::vfs::{OpenHow, DirEmit, Iattr, Kiocb}` · `kobako_codec::msgpack::Error` · `kobako::{Error, ArgumentKind, Failure, YieldError, Receiver, Extension, Options, Stdio, Verb}` · `kobako::msgpack::ValueReceiver` · `kobako_wasmtime::Config` · `kobako_runtime::egress::{Entry, HeaderRewrite, Credential, Placement, Policies, Request, Name, Connection, Endpoint, HttpRule, Protocol, Addresses}` · `kobako_runtime::net::{Mock, Hold, IpProtocol, LookupError, TrustedCaError}` · `kobako_runtime::trace::{Event, SpanId, Key, Phase, Value}` |
| **append-only, read by an older peer as `Undefined`** | `kobako_transport::envelope::FaultKind` |
| **append-only, read by an older peer as `Unknown`** | `kobako_transport::envelope::{Downcall, Upcall}` |
| **append-only, a record an older peer skips or refuses as its sender marked** | `kobako_transport::envelope::Preamble`, re-exported from `kobako_core` |
| **stable · exhaustive, and governed by the ABI version too** | `kobako_transport::abi::*` · every other `kobako_transport::envelope::*`, seven re-exported from `kobako_core` |
| **experimental** | `kobako_runtime::{Runtime, GuestInstance, DispatchHandler, Answer, Exception, Yielder, Parker, ThreadParker, Recorder, TraceBuffer}` · `kobako_runtime::sched::pause` · every other public name of `kobako-runtime` |

A re-export keeps the grade of what it re-exports. The `kobako` root re-exports
`Usage`, `Delays`, `Delay`, `Event`, `Fault`, `FaultKind`, `OkMessage`, `Access`, `Policy`, `MountRequest`, `Profile`, and `Filesystem`.
`kobako::trace` re-exports what an `Event` is made of: `Event`, `SpanId`, `Key`, `Phase`, and `Value`.
`kobako::filesystem` re-exports `kobako_runtime::filesystem`, which names every type
a filesystem's operations take, so each name there keeps the grade above.
`kobako::egress` re-exports `kobako_runtime::egress`, and `kobako::net` re-exports `kobako_runtime::net`.

### Fixed Pillar

Two things stay fixed, and the Ruby frontend takes no codec seam.

| Fixed | Why |
|---|---|
| the **envelope** and the **ABI surface** | the same for every assembly, which makes the parts interchangeable at all |
| the Ruby frontend's codec, MessagePack | Ruby's native choice, which the gem speaks directly |

Both wire parts live in `kobako-transport`, which depends on nothing, so an
implementer picks up the fixed pillar without anyone else's choices
(→ [`wire/README.md`](../wire/README.md)).

## Payload Codec

A codec owns the payload positions and nothing else. The envelope routes and
attributes without reading a payload byte, so a new codec leaves the envelope, the
ABI, and the version untouched.

A guest fills the positions its codec serves. A Rust host reaches every position,
because each has a byte-level entry, and the `msgpack` feature adds the bundled
codec's spelling beside it.

| Position | Byte-level entry | `msgpack` spelling |
|---|---|---|
| dispatch arguments and answer | `Receiver` | `ValueReceiver`, `into_receiver` |
| `run` payload | `RunPayload::from_bytes`, `RunPayload::from_fn` | `RunPayload::from_values` |
| yield | `Yielder::call_payload` | `Yielder::call_values` |
| invocation result | `Execution::payload` | `Execution::value` |
| object behind a handle | `Handles::resolve`, `Execution::resolve` | `resolve_as` |

A handle is resolved by id, since spelling a handle is the codec's job and reaching
the object is not. Each spelling is a thin wrapper over its entry, so another
codec's overlay is written outside the SDK as extension traits over the same entries.

### Codec Obligations

A codec fills positions, not an encoding. Writing a value is the floor every codec
owes. Each other position it serves or refuses as unserved, so a missing feature
reads apart from a broken guest.

| Position | What serving it obliges | Why |
|---|---|---|
| Yield reply ok body, outcome ok body | one value — **the floor** | every invocation answers an outcome |
| Call payload, run payload | positional and keyword arguments, distinguishably | `public_send` and an entrypoint do not interchange them |
| Yield call | the arguments alone, as a plain list | a yield carries no keywords |

How an unserved position refuses, and why a call owes its reply, is specified in
[codec](../spec/behavior/codec.md). Keep keywords apart from the rest arguments: a
codec folding them together makes `KV.get(key, limit: 9)` lose `limit:` with nothing
raising.

A handle representation is optional. Without one, handles ride only the envelope's
`target` field: a guest still reaches a stateful receiver and only forgoes passing
handles as arguments. A reply's fault body is no codec position either. A fault is
kobako's own data and rides the envelope, so a codec neither encodes nor reads one.

### Naming the Codec

A guest shell names its codec once, on the associated type.

```rust
impl MrbGuest for MyGuest {
    type Codec = MyCodec;              // implements PayloadCodec
    fn init_gems(mrb: &Mrb) -> Result<(), beni::Error> { Ok(()) }
}
```

A Rust host names its choice by what it builds against. Every `msgpack` spelling,
including the `Value` they speak, lives in the `msgpack` module rather than the crate
root. Turning the feature off removes a spelling rather than leaving a hole, and a
host with its own codec then implements the byte-level surface. `run` takes
whichever payload it is handed, so the feature governs what a host is offered, never
what it can reach.

A failure the host's own codec meets is reported in kobako's attribution, so a host
app rescues it the same whichever codec met it.

| The host's codec meets | It reports |
|---|---|
| a host object past what one invocation holds | `?` on `Handles::alloc`, in a dispatch or a `RunPayload::from_fn` |
| a result it cannot read | `Error::invalid_result`, with its own account as the diagnostic |
| a result naming a handle the invocation never issued | `Error::unknown_handle` |

A type implementing two codecs' receiver traits has two `into_receiver` in scope.
Name one (`ValueReceiver::into_receiver(kv)`): binding an object is choosing the
codec the guest reaches it through.

### Codec-free Builds

Replaceability is a property of the dependency graph, not a flag. Each tier reaches
a codec only where it asks for one.

| Crate | Codec it reaches |
|---|---|
| `kobako-transport`, `kobako-core` | none |
| `kobako-mruby` | `MsgpackCodec` only with its `msgpack` feature |
| `kobako-wasm` (shipped shell) | MessagePack, by asking for it |
| `kobako` (Rust SDK) | the `Value` surface, `msgpack` on by default |

A shell naming its own `MrbGuest::Codec` never asks for `msgpack`. The SDK defaults
to a codec because an embedder names it directly; with the feature off it reaches no
payload codec.

`crates:graph` and `wasm:graph` hold each tier to that table in the default gate, on
every push and pull request. A tier's tests are held to it too, since a library whose
tests still need a codec has not moved it out of the code. A `[dev-dependencies]`
codec is allowed, because no consumer installs it.

## Capability Set

`MrbGuest::init_gems` installs the shell's gems onto the freshly booted VM. Each gem
is a `beni::Gem`; `kobako-io`, `kobako-regexp`, and `kobako-json` are the worked
examples, and none depends on `kobako-mruby`. A shell installing nothing still boots
(→ [mruby](../spec/behavior/mruby.md)).

```rust
struct Greeter;

impl beni::Gem for Greeter {
    fn init(mrb: &Mrb) -> Result<(), beni::Error> {
        let class = mrb.define_class(c"Greeter", mrb.class_object())?;
        class.define_method(mrb, c"hello", beni::method!(hello, 1))?;
        Ok(())
    }
}

// A fixed argument list arrives as typed parameters; a failure goes back
// as `Err`, which beni raises at the guest call site.
fn hello(mrb: &Mrb, _self: Value, name: Value) -> Result<Value, beni::Error> {
    let who = String::try_convert(name, mrb)?;
    Ok(mrb.str_new(format!("hello {who}").as_bytes()).as_value())
}
```

That is the whole of a gem. It ships no Ruby source and needs no `mrbc` pipeline, so
the surface a guest sees is the one the Rust file registers.

A gem reaching the host goes through wasi-libc, or Rust's `std` over it. Its files
and sockets then share one descriptor table with `kobako-io`'s, so `IO.select` waits
on either. Binding `wasi:*` directly adds only what wasi-libc cannot give, such as a
bounded name lookup; a socket opened that way stands outside the table.

### Carrying Rust Data

A class that carries Rust data rather than Ruby state is declared with
`#[beni::wrap]`, and the gem marks its carriers as it installs. The carrier-class
rules themselves are beni's.

```rust
#[beni::wrap(class = "Counter", name = "Greeter::Counter")]
struct Counter {
    hits: u32,
}

// inside the gem's init
mrb.define_class(c"Counter", mrb.class_object())?;
Counter::mark_carriers(mrb)?;
```

### Reaching the Host

A gem that reaches the host names one more tier: `kobako-mruby`, whose `dispatch`
rounds one call through the host. A method taking a block passes it along, as the
block read off its own frame or `None`; that is the whole obligation. A guest that
is not mruby calls `kobako_core::proxy::dispatch` directly and states the
`block_given` bit itself. A yield names the open call whose block it runs. So the
guest counts every call it has open, block or not, from `0` at the outermost.

```text
gem ---> dispatch (a) ---> Service
            ^                 |
            +--- yield (b) ---+
```

- (a) `dispatch(CallMessage, Option<Proc>)`; the block parks for the call.
- (b) A yield downcall re-enters while the `dispatch` frame is still on the stack.

That tier carries no payload codec, so the gem still names its own. It writes the
payload straight into the `CallMessage` before calling and decodes the answer after,
so a guest-side raise stays clear of the parked block.

### Block Failures

A service that lets a block's failure go answers the call with a `block` fault. Its
`seq` names the yield that failed, counted from `0` as the host sends them.

| Guest | Answers a `block` fault by |
|---|---|
| `kobako-mruby` | continuing the exception that yield's block raised |
| another, counting its yields | the same, from what it kept |
| another, ignoring `seq` | reporting it as any other fault |

## Flags

`MrbGuest::apply_flag` receives each flag the host set, before any binding or snippet,
and answers whether the shell recognises it. The default recognises none. An `Err`
means the guest binary could not start the run, which the host raises as `SandboxError`.

```rust
fn apply_flag(mrb: &Mrb, flag: &Flag) -> Result<bool, Error> {
    match flag.name.as_str() {
        "strict_mode" => {
            mrb.define_global_const(c"STRICT", true)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}
```

The host marks each flag, so the marking follows what a skipped flag would change.

| A skipped flag | Mark it | Unrecognised, the run |
|---|---|---|
| changes nothing a script observes | advisory | goes on without it |
| enables something a script uses | critical | fails with `UnsupportedFlagError` |
| imposes a restriction | critical | fails rather than run unrestricted |

A guest binary that never asks for its `preamble` recognises no flag, so the host
answers for it by the same table.

The host app sets each flag for every invocation, critical unless marked advisory.

```ruby
sandbox.flag(:strict_mode)                         # critical
sandbox.flag(:compile_cache, "on", advisory: true) # skipped where unrecognised
```

The Rust SDK spells these `flag(name, value)` and `flag_advisory(name, value)`;
an empty value is a plain switch.

## Guest Replacement

A shell replaces one invocation flow, or the whole guest, and the host cannot tell
the difference.

| Replace | Implement | Obligation |
|---|---|---|
| one invocation flow | that `Guest` method, not forwarded | answer with its outcome, yield reply, or compile reply |
| the whole guest | `kobako_core::Guest` + `export_guest!` | the ABI's exports, import, and version |

`MrbGuest` provides `eval`, `run`, `main`, `yield_to_block`, and `compile` over mruby. A non-mruby guest
skips `kobako-mruby` entirely. `wasm/kobako-wasm` takes this same path, so the
shipped shell is not privileged. The ABI is in
[`wire/abi.md`](../wire/abi.md).

## Wasm Engine

`crates/kobako-runtime` is the engine-free layer, and `crates/kobako-wasmtime` is
one Wasm driver built on it. A Wasm driver of your own carries the Rust SDK above it
through `Sandbox::with_runtime`. Every part below is experimental: kobako promises
none of it while its own WASI host layer reshapes the runtime.

| Part | Names |
|---|---|
| Engine seams | `Runtime`, `DispatchHandler`, `Yielder` |
| host ABI endpoint | `endpoint`, over a `GuestInstance` the Wasm driver implements |
| files | `vfs`, with `File` and `cp_new_stat` |
| declared profile | `Profile`, with `clock_due` for a wait |
| per-invocation types | `Snapshot`, `Completion`, `Capture`, `Usage`, `Trap` |

`File` answers what a guest may do with an open file, and `cp_new_stat` what it sees
of an entry under its cred's profile.

The Rust SDK takes a Wasm driver at `Sandbox::with_runtime` and keeps the whole tier
above it: catalog, handles, snippet replay, extension composition. `Sandbox::new` is
the same path with the bundled `kobako_wasmtime::Driver`.

### Engine Encoding

A Wasm driver encodes each ABI onto its engine, and the runtime beneath it decides
every answer (→ [`isolation/README.md`](../isolation/README.md)).

| Imports a guest binary links | The driver answers them through |
|---|---|
| `wasi:filesystem` and the standard streams of `wasi:cli` | `vfs` and a resource table |
| `wasi:sockets`, `wasi:http`, and the `wasi:io` they stand on | `net`'s namespace, nameserver, and L7 proxy, and a resource table |
| the kobako ABI's `upcall` and `preamble` | `endpoint` |

### Engine Options

Only the profile and each invocation's grants cross that seam. The engine's own caps
are configured where the Wasm driver is built
(→ [runtime](../spec/behavior/runtime.md)).

| Option | Left at its default |
|---|---|
| `Runtime::compile` | compiles nothing; the SDK replays the preloaded source |
| `Runtime::supports` | supports no grant; the SDK refuses a mount |
| `Runtime::profile` | required; the SDK checks the profile it declares |

### Engine-free Builds

As with the codec, the engine's replaceability is a property of the dependency graph.

| `kobako` build | Way in |
|---|---|
| `wasmtime` feature on (default) | `Sandbox::new` or `Sandbox::with_runtime` |
| `wasmtime` feature off | `Sandbox::with_runtime` only; no engine reached |

`crates:graph` holds the SDK to that table in the default gate, on every push and
pull request.

The Ruby frontend takes no such seam. `Kobako::Runtime` is pinned to
`kobako_wasmtime::Driver`, so choosing an engine there means choosing a different
frontend.

## Filesystem

A filesystem made from any `impl FileSystemType` plugs in behind a mount, and an
overlay stacks filesystems as layers. The mount decides what a guest may do, so the
filesystem behind it need not.

```text
FileSystemType --> Filesystem --> Mount (a) --> guest
                       |
                       +--> Layer (b) --> Overlay --> Mount
```

- (a) Placed at a guest path; it allows reading, or reading and writing.
- (b) The overlay stacks filesystems; it is mounted as one filesystem.

What each method owes is in the rustdoc of `FileSystemType`, `InodeOperations`,
`FileOperations`, and `DentryOperations`, which an editor shows as you implement them.
