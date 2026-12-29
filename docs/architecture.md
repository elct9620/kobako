# Architecture

This is kobako's one global map. It names each part, the seams between them, and the rules that hold across all of them. Every detail lives in a Context document this map links to.

| Question | Section |
|---|---|
| what kobako adds to an Engine | Bird's Eye |
| where kobako meets WASI, now and later | WASI Standards |
| which part owns this | Code Map |
| what every assembly shares | Fixed Pillar |
| where a replacement plugs in | Seams |
| what stays in the core | Thin Core |
| what a word means where | Contexts |
| what must never exist | Invariants |
| which reference decides a behavior | Baselines |
| what happens when an Engine cannot do something | Capability Negotiation |

Which level a user stands on is in [`guides/assembly-levels.md`](guides/assembly-levels.md).

## Bird's Eye

An Engine is the WebAssembly runtime that executes a Guest Binary, such as wasmtime. kobako builds only what an Engine's native WASI cannot give but kobako's guarantees need.

| kobako provides | Because |
|---|---|
| every `wasi:filesystem` and `wasi:cli` import | the guest's root is a descriptor, and one table answers every call reading one |
| every `wasi:sockets` and `wasi:http` import, and the `wasi:io` they stand on | a socket must pass the endpoints a Grant names, which no Engine knows |
| the monotonic clock's `subscribe-duration` | its pollable waits in kobako's `wasi:io`, beside a socket's |
| `get-random-bytes`, a page at a time | a run must stay within its deadline and its memory as it reads entropy |
| the preview1 adapter around a core module | a Guest Binary built for preview1 must reach the same answers |
| the host side of the kobako ABI | no Engine knows that ABI |

The arguments, the environment, a clock's reading, and entropy come from the Engine's WASI sources, the frozen ones wired in. Process and scheduling stay with the Engine.

```
+-------------+
| host model  |
+------+------+
       | Runtime
       v
+-------------+  drives   +--------------+
| Wasm Driver |---------->| Engine       |
+--+-------+--+           +------+-------+
   |       ^                     | runs
   | asks  | imports             v
   |       |              +--------------+
   |       +--------------| Guest Binary |
   v                      +--------------+
+----------------+
| kobako-runtime |
+----------------+
```

- The host model is a Frontend and its Codec; it drives a Wasm Driver through the `Runtime` trait.
- The Wasm Driver encodes each ABI onto the Engine. It keeps only a syscall entry's own checks and the steps only its ABI has.
- `kobako-runtime` decides every other answer kobako provides.

## WASI Standards

kobako meets WASI at one layer and follows its versions by adding encodings. Why that layer, and when a version is taken up, are in [`isolation/README.md`](isolation/README.md).

| Question | Answer |
|---|---|
| where kobako replaces WASI | the WASI 0.2 imports, answered over `kobako-runtime` |
| what a Wasm Driver runs | a component, so the Engine moves each list across |
| how it enters one | the kobako ABI's downcall, or a command's `wasi:cli/run` where none is exported |
| where a core module meets WASI | through the preview1 adapter its Wasm Driver wraps it in at load |
| where a guest walks a path | the `wasi:filesystem` host |
| how a new WASI version joins | as its own encoding; older ones adapt to it |
| what every version shares | the one `kobako-runtime`, which holds the Open File |
| how a guest reaches WASI | through wasi-libc; `wasi:*` only for what it cannot give, never a descriptor |

A guest's files and sockets share wasi-libc's one descriptor table, as Linux's do, so a capability gem built on wasi-libc runs beside kobako's own. Binding `wasi:*` directly adds what POSIX cannot say, such as a bounded name lookup or HTTP, and is revised with each WASI version.

## Code Map

`kobako-transport` is the grammar both ends share. `kobako-codec` is a Codec beside it: MessagePack is the one kobako ships. Every other part is an endpoint assembling those two into a model of its own.

```
 HOST                             :  GUEST (wasm32)
                                  :
 +----------+                     :  +--------------+
 | lib/     |                     :  | kobako-wasm  |
 | Ruby gem |                     :  | shell        |
 +----+-----+                     :  +------+-------+
      |                           :         | builds on
 +----v-----+     +----------+    :  +------v-------+
 | ext/     |     | kobako   |    :  | kobako-mruby |
 | bridge   |     | Rust SDK |    :  | guest model  |
 +--+----+--+     +-+------+-+    :  +------+-------+
    |    |          .      |      :         | calls
    |  +-v----------v-+    |      :  +------v-------+
    |  | kobako-      |    |      :  | kobako-core  |
    |  | wasmtime     |    |      :  | guest ABI    |
    |  +------+-------+    |      :  +------+-------+
    |         | asks       |      :         |
 +--v---------v------------v--+   :         |
 | kobako-runtime             |   :         |
 +-------------+--------------+   :         |
               |                  :         |
               v                            v
 +----------------------------------------------+
 | kobako-transport                             |
 +----------------------------------------------+
```

- The dotted edge is optional: the Rust SDK builds without `kobako-wasmtime`.
- `lib/` reaches the rest only through `ext/`, the Ruby gem's native half and part of its host model.
- `kobako-codec` sits beside `kobako-transport`; the Rust SDK and `kobako-mruby` take it optionally. The Ruby gem builds values with the msgpack gem and asks `kobako-codec` which payloads it may build.
- The Guest Binary's variants are in [`guides/variants.md`](guides/variants.md).

### Part Ownership

Each part owns one concern. Its dependencies on other kobako parts may only point the way this table does.

| Part | Owns | kobako parts it uses |
|---|---|---|
| `kobako-transport` | the Envelope and the ABI's values | none, ever |
| `kobako-codec` | the payload Codecs, one namespace and feature per Codec | transport |
| `kobako-runtime` | the contract: `Runtime`, `DispatchHandler`, `Yielder`, `Profile`, `Limits`, `Snapshot`, `Grant`, `Egress`, `Policy`, `Stack`, `Resolver`, `Errno`, `error` | transport |
| `kobako-runtime` | what a sampled run records into: `Recorder`, `TraceBuffer` | transport |
| `kobako-runtime` | what every Driver keeps: `endpoint`, `cred`, `vfs`, `security`, `Mount`, Filesystems, `net` | transport |
| `kobako-runtime` | what those wait and count on: `sched`, `fork`, `wait`, `locking`, `memcg` | transport |
| `kobako-wasmtime` | one Wasm Driver, `kobako_wasmtime::Driver`, its WASI 0.2 encoding, and its preview1 adapter | runtime, transport |
| `kobako` | the Rust SDK: `Sandbox`, `Receiver`, `Handles`, `Execution` | transport, runtime, wasmtime *(optional)*, codec *(optional)* |
| `lib/` | the Ruby gem, its own Codec, and its OpenTelemetry subscriber | the native ext |
| `ext/` | the magnus bridge: Ruby values to Envelopes, objects to a Filesystem or egress entry | runtime, transport, codec, wasmtime *(to build the runtime)*, value classes `lib/` defines |
| `kobako-core` | the guest ABI: `Guest`, `export_guest!`, the dispatch proxy, the Sandbox's Panic | transport |
| `kobako-mruby` | the mruby guest model: `MrbGuest` flows and the bridge gem | core, transport, codec *(optional)* |
| `kobako-io` · `-regexp` · `-json` | capability gems: guest-local behavior, no wire | none |
| `kobako-wasm` | the shipped shell, naming the Codec and the gem set | core, mruby, io, regexp *(optional)*, json *(optional)* |
| `kobako-baker` | the build-time bake of the boot state into an artifact | transport |
| `kobako-parity` | the Rust half of the parity harness, never published | kobako, codec |

### Outside Crates

Two rules hold for outside crates across every part. Each other outside crate states its reason in the `Cargo.toml` that names it.

| Rule | Why |
|---|---|
| `kobako-transport` takes no dependency, third-party included | taking it means taking no one else's choices |
| `wasmtime-wasi` sits only under `kobako-wasmtime` | it holds the arguments, environment, clocks, and entropy a guest reads |

### Workspaces and Shipping

Three Cargo workspaces keep the host and guest dependency graphs apart.

| Workspace | Members | Target |
|---|---|---|
| root `Cargo.toml` | `ext/kobako` | host |
| `crates/` | `kobako`, `kobako-codec`, `kobako-parity`, `kobako-runtime`, `kobako-transport`, `kobako-wasmtime` | host |
| `wasm/` | `kobako-core`, `kobako-io`, `kobako-json`, `kobako-mruby`, `kobako-regexp`, `kobako-wasm` | wasm32-wasip2 |

`kobako-baker` sits under `wasm/` in a workspace of its own, which keeps wizer and wasmtime out of the guest graph.

Each Guest Binary ships as a WASI 0.2 component.

The Ruby gem ships `lib/`, `ext/`, the three crates `ext/` depends on, and `data/kobako.wasm`. It leaves out the `crates/` workspace manifest, so those crates resolve as standalone packages and inherit nothing from it.

## Fixed Pillar

`kobako-transport` is the same at every level and in every assembly. It depends on nothing, so taking it means taking no one else's choices. Everything depends on it, so a host, a Codec, and a guest can be chosen independently.

```
+- Envelope (kobako-transport) ------------------------+
| routing, outcome      +- payload -----------------+  |
| read here             | never read here           |  |
|                       +---------------------------+  |
+------------------------------------------------------+
```

A payload rides inside the Envelope untouched, which makes the Codec replaceable. Routing a message and attributing its outcome never read a payload byte. Swapping the Codec therefore leaves the Envelope, the ABI, and the version alone; the layers are in [`wire/README.md`](wire/README.md).

## Seams

An assembly composes replaceable parts around the fixed pillar. Each line names what can be swapped on its right-hand side; `kobako-runtime` is what every Wasm Driver keeps.

```
Sandbox        = host model . Wasm Driver . kobako-runtime . Guest Binary
Wasm Driver    = Engine + WASI 0.2 encoding              (kobako-wasmtime)
kobako-runtime = host ABI endpoint + VFS + socket layer + nameserver + L7 proxy
Guest Binary   = guest ABI endpoint + guest model + gems (kobako-wasm)
host model     = Frontend + Codec                        (ext/ + lib/ | kobako)
guest model    = flows + Codec                           (kobako-mruby | own Guest)
message        = Envelope . payload                      (transport . codec)
```

Three boundaries separate them. The kobako ABI is what a Guest Binary is built against; the two seams are where a replacement plugs in.

```
        seam H             kobako ABI           seam G
          :                   :                   :
  host    :   host ABI        :      guest ABI    :   guest
  model <-:-> endpoint <------:------> endpoint <-:-> model
          :   (kobako-runtime):    (kobako-core)  :   (flows)
```

| Seam | Contract |
|---|---|
| seam H | `kobako-runtime` |
| seam G | `Guest`, and `proxy`'s `dispatch`, `enter_span`, `exit_span` |
| between the endpoints | `kobako-transport` |

A Wasm Driver replaces the Engine and its encoding of each ABI, and keeps `kobako-runtime`. A guest replaces only its model and keeps `kobako-core`.

### Seam Crossings

A seam carries typed Envelopes and payload bytes, never encoded Envelope bytes. A change to the wire therefore stays inside the endpoints and `kobako-transport`. The table lists what a Frontend or an Engine reaches across into `kobako-runtime`; how the Wasm Driver encodes WASI onto the runtime is its own.

| Crosses a seam | As |
|---|---|
| Call, Run, Reply, Yield Reply, Compile Reply, Outcome, Preamble | a `kobako-transport` type, or its fields |
| a payload | bytes only a Codec reads |
| a result that does not frame | a `Trap` |
| a host resource the guest reaches through WASI | a `Grant`, such as a `Mount` |
| a path call the guest makes beneath a Mount | a `vfs` operation |
| a lookup, a connection, or a request the guest makes | a socket layer or L7 proxy call, past the entries' policies |
| how a connection or a request leaves the host | a `Stack` |
| how a name the guest or a request names is answered | a `Resolver` |
| how a Frontend's thread sleeps and is woken, and which task it carries | a `Parker`, registered once |
| a Frontend's thread whose wait any signal ends, for its entry to make again | `Parker::is_interruptible` |
| the task a Frontend's thread carries, or a run its owner waits out | `Task::current`, `Task::with_owner` |
| a run's task, made, or carried by a thread taking the run over | `Task::default`, `Task::carry` |
| a frontend stopping a run its host gave up, or ending one wait of it | `Task::interrupt`, `Task::signal` |
| a wait no Frontend schedules, sleeping on its own | `sched::own_parker` |
| a Frontend's state a forked child must not inherit | `fork::ProcessLocal` |
| what a Frontend's process lends a run and alone takes back | `fork::Loan` |
| a descriptor a Frontend holds for a run yet to start, which a forked child closes | `fork::CloseOnFork` |
| what a process lets go of, or refuses, before it forks | `Bind::drop_kept_directories`, `net::first_trusted_host` |
| a frontend's own call into the runtime, its signals held until the call returns | `sched::run_syscall` |
| a frontend's thread waiting for its frontend to let it run again | `sched::wait_to_run` |
| where a frontend or an engine takes its run's fatal signal | `sched::exit_to_user_mode_loop` |
| why a run stops as a host call returns, its host giving up included | `Calls::syscall_exit_to_user_mode` |
| a step of a Frontend's long call that a stopping run ends | `sched::stop_if_fatal` |
| an Engine's wait for what a guest polls | `wait::do_poll`, `PollTable` |
| a Frontend giving up on an Invocation its callback cannot answer | `DispatchHandler::abandoned` |
| a Service's failure, as the host reports it for the trace | an `Exception` beside the Reply in an `Answer` |
| a service's answer a frontend cannot write | `dispatch::unwritable_answer` |
| the failure a Frontend's verb raises for an Outcome or an exit, and its root's exit | `Entry::verb`, `snapshot::completion_exit_of`, `snapshot::exit_failure`, `snapshot::exit_message`, `snapshot::unsupported_failure` |
| a run a Frontend opens as a process, and the host pipes its standard streams stand on | `Entry::Main`, `ChildPipes` |
| a guest file an Engine opens over a host pipe | `filesystem::host_pipe_reader`, `filesystem::host_pipe_writer` |
| the pipe a Frontend makes for a process's standard stream | `filesystem::child_pipe` |
| the failure a Frontend's yield raises for a block the Guest Binary does not serve | `yielder::UNSUPPORTED_YIELD_MESSAGE` |
| the refusal of a yield whose arguments pass the message cap | `yielder::refuse_oversized` |
| a Frontend's own call into host code, outside the run's time | `sched::pause` |
| where a sampled run's tracepoints write | a `Recorder`, handed to `invoke` |
| a Frontend's own tracepoint, as a callback into the Host App; forced when let go | `trace::Span` |
| what a Frontend's own span carries | `trace::Key`, `trace::Payload`, `trace::Value` |
| the root span a Frontend opens, and the exception a span of its closes with | `trace::ROOT_SPAN`, `trace::EXCEPTION`, `trace::Value::from`, `trace::Value::errno_exception` |
| a run's content, recorded when its Frontend asks | `TraceBuffer::with_content`, `Entry::content`, `Snapshot::content`, `trace::wire_field`, `trace::source_field`, `trace::argv_field` |
| a sampled run's trace, back to its Frontend | the `Trace` a `TraceBuffer` finishes into, and its `trace::Phase` |
| the spans an Engine writes for a run, and how the `sandbox:guest` span ends | `trace::INSTANTIATE_SPAN`, `trace::SANDBOX_GUEST_SPAN`, `snapshot::exit_sandbox_guest_span` |
| an Engine's growth, charged to `memory_limit`, and how a run failing after a refusal ends | `MemoryBudget`, `snapshot::attributed_trap`, `snapshot::completion_of` |
| an Engine's downcall, carrying each list as bytes | a `GuestInstance` |
| a list the guest names past the message cap, and a downcall that failed | `endpoint::TooLarge`, `endpoint::DowncallError` |

## Thin Core

`kobako-runtime` is an assembly point, and it stays small. It holds only what every assembly shares; full features plug in at its seams. Each part sits in one class below, and a part kept in the core names the guarantee that needs it.

| Class | Holds | Example |
|---|---|---|
| standard | behavior to a reference | the VFS, the socket layer |
| primitive | a shared mechanism | the wait queue, poll, the trace buffer |
| encoding | an ABI put onto an Engine | a Wasm Driver's WASI 0.2 |
| extension | a replaceable part, defaulting to a crate | a Filesystem, the L7 proxy |
| outside crate | a crate taken as it is | rustls, `wasmtime wizer` |
| own | what nothing existing covers | the kobako ABI, the mruby guest |

### Lightweight Crates

A crate an extension's default takes is lightweight, as mio is. Outside Crates, above, holds the rules every crate meets.

| Trait | mio's case |
|---|---|
| one primitive | poll alone |
| no runtime or policy | hyper takes only its `rt` traits |
| every platform | epoll, kqueue, IOCP |
| a measured cost | the ext shrank as it replaced ureq |

## Contexts

A Context is an area with its own vocabulary and rules. A name is judged inside its Context. One word may mean two things in two Contexts, as the Filesystem's Overlay and a Codec's overlay do. The glossary keeps one section per Context.

| Context | Owns | Lives in | Detail |
|---|---|---|---|
| Host | the Sandbox lifecycle, what the guest may call, how a failure reaches the Host App | `lib/`, `kobako` | the header comment of `lib/kobako.rb`, [`guides/security.md`](guides/security.md), [`process/parity.md`](process/parity.md) |
| Wire | the Envelope, the tag registry, the Codecs, the names a guest interns | `kobako-transport`, `kobako-codec`, `kobako-core`, both `msgpack` overlays, `lib/kobako/{codec,payload}/`; its bridge in `ext/` | [`wire/`](wire/README.md) |
| Isolation | the Engine, the Wasm Driver, the Ambient authority a Profile grants | `kobako-runtime`, `kobako-wasmtime`, `ext/` | [`isolation/`](isolation/README.md) |
| Filesystem | Mounts, Policies, the VFS, the Filesystems | `kobako-runtime`'s `filesystem`, `vfs`, `security`, `mount`; the `wasi:filesystem` encoding; their bridges in `ext/`, `lib/` | [`filesystem/`](filesystem/README.md) |
| Network | the named entries, their endpoints, the sockets | `kobako-runtime`'s `egress`, `net`, socket hooks; the `wasi:sockets` encoding; its bridges in `ext/`, `lib/` | [`network/`](network/README.md) |

The guest has no Context of its own. Its words are either shared or the Wire's, and the capability gems speak CRuby's. The Ruby gem's tiers and placement rules are in the header comment of `lib/kobako.rb`.

### Context Relations

A word crosses a Context only at an interface, which translates it.

```
+- Everywhere -------------------------------------------+
|                                                        |
|  Host --Codec overlay--> Wire <--Codec overlay--       |
|   |                                          guest     |
|   | ext/                                               |
|   v                                                    |
|  Isolation --Grant--> Filesystem, Network              |
+--------------------------------------------------------+
```

| Between | Relation | Translated by |
|---|---|---|
| Host or guest, and Wire | each endpoint takes the Fixed Pillar unchanged | its Codec overlay |
| Host and Isolation | the Host drives the Wasm Driver | the `kobako-runtime` contract, through `ext/` for Ruby |
| Isolation and Filesystem | the Filesystem conforms to the Grant contract | `Grant`, `Mount` |
| Isolation and Network | the Network conforms to the Grant contract | `Grant`, `Network` |

A Frontend hands every Context's words to the Host App, and an ABI endpoint reads the Wire's for its side. A word used there stays in the Context that defines it. A new kind of Grant joins as a Context beside Filesystem, conforming to the same contract.

## Invariants

These rules are written as what never exists, so a single counterexample breaks one. A rule naming no part holds across every part and build; one naming a part holds within it.

| Never exists | Kept by |
|---|---|
| a dependency of `kobako-transport`, third-party included | its `Cargo.toml` |
| a kobako part depending against Part Ownership | each `Cargo.toml` |
| a Codec in the default graph of `kobako-transport`, `kobako-core`, `kobako-mruby` | `crates:graph`, `wasm:graph` |
| a Codec or an Engine `kobako` cannot build without | `crates:graph` |
| magnus beneath `kobako-wasmtime` | `crates:graph` |
| Envelope bytes read or written outside the two ABI endpoints | `kobako_runtime::endpoint`, `kobako-core` |
| a Frontend or guest model that encodes, decodes, allocates, or packs | the Seam Crossings |
| an answer the Wasm Driver decides, beyond its entry checks and ABI-only steps | `kobako-runtime` |
| a call that succeeds where POSIX refuses it | each divergence being a refusal |
| a document linked or cited from source code, comments and tool output included | each comment stating its own intent |
| a guest crate on `beni` that skips libmruby on a build | no linked-only `cfg` |
| a Codec namespace under the Ruby gem's `Kobako::Codec` | Ruby has MessagePack only |
| a cycle through the locks or their lock groups | [`locking/`](locking/README.md), `locking:check` |
| a cycle through the tiers an invocation waits on | [`resources/`](resources/README.md), `resources:check` |
| a Ruby frame on a stack that holds a guest's Wasm frames | the Ruby gem's guest threads |

What a successful stat reports, such as an inode number, follows the Profile. `kobako-wasmtime` links no magnus, so a span with the GVL released cannot reach a Ruby value.

## Baselines

Behavior lives in the spec under [`spec/`](spec/). Each layer is judged against its own reference, and this order settles a conflict between them. How to apply it while writing code is in [`process/convention.md`](process/convention.md).

```
 order  source                    what it may do
 1      security                  refuse more; never succeed differently
 2      the newest WASI contract  bound what crosses; older versions adapt to it
 3      each layer's reference    decide the answer within its own layer
 4      a scenario                state each difference 1 or 2 forces on 3
```

Security wins because the guest is untrusted, and a refusal is the only departure that stays safe. The WASI contract comes next, since the guest speaks nothing else.

### Layer References

Each row names the one reference a layer's spec and code are judged against.

| Layer | Reference | Detail |
|---|---|---|
| `vfs` | Linux's VFS, in behavior and logic | [`filesystem/README.md`](filesystem/README.md) |
| `net` socket layer | Linux's sockets down to `proto_ops` | [`network/README.md`](network/README.md) |
| `net` network stack | gVisor's `inet.Stack` | [`network/README.md`](network/README.md) |
| `net` name resolution | glibc's resolver | [`network/README.md`](network/README.md) |
| `net` L7 proxy | Envoy, for HTTP and upstream TLS | [`network/README.md`](network/README.md) |
| `net` ruleset | Cilium's network policy, for how rules join | [`network/README.md`](network/README.md) |
| `filesystem` | the spec | [`spec/`](spec/) |
| WASI host layer | WIT; where it leaves room, wasmtime-wasi | WASI Host Layer, below |
| guest Ruby | CRuby 3.4 on Linux in behavior; mruby in wording | [`spec/behavior/network.md`](spec/behavior/network.md), [`spec/behavior/regexp.md`](spec/behavior/regexp.md) |
| the two Frontends | each other | [`process/parity.md`](process/parity.md) |
| the Ruby gem's errors to a Host App | CRuby's core classes for a mistake in a call | [`process/convention.md`](process/convention.md) |
| names and wording | the convention | [`process/convention.md`](process/convention.md) |
| a test's verdict | the test rules | [`process/testing.md`](process/testing.md) |

Guest Ruby covers `kobako-io` and every capability gem. Regexp alone aims to come close to CRuby, not to equal it. Linux means its latest stable release, never a release candidate, so a reference holds still while kobako is judged against it.

### WASI Host Layer

kobako implements the WASI host layer itself, over `kobako-runtime`, so each source below plays one part.

| Source | Part |
|---|---|
| WIT | the contract: the calls, types, and error codes that cross |
| wasmtime-wasi | the reference implementation, matched where the contract leaves room |
| wasi-testsuite | the acceptance check, run through the preview1 adapter |
| Linux | the answer itself, decided inside `kobako-runtime` |

An error is decided inside by Linux, crosses as the error code the WIT maps it to, and must be one wasi-testsuite accepts. A preview1 call reaches the WASI 0.2 answer through the preview1 adapter, and WASI 0.2 takes no shape for preview1 ([`filesystem/preview2.md`](filesystem/preview2.md)).

## Capability Negotiation

A Wasm Driver whose Engine cannot do something natively says so, and the Frontend refuses by the Host App's floor. kobako does not fill an Engine's native gap.

| Mechanism | Declares | On a mismatch |
|---|---|---|
| `Runtime::profile` | the Profile the Wasm Driver built | the Frontend refuses below the floor |
| `Runtime::supports` | each kind of Grant it presents | the Frontend refuses an unsupported Grant |

A Wasm Driver whose Engine cannot freeze the clock therefore declares permissive. A Flag is no negotiation: a Guest Binary skips one it does not know unless it is critical, as [`wire/README.md`](wire/README.md) grows it.