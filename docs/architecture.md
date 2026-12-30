# Architecture

This is the map of the whole project, for whoever changes it. It gives each part's job, and the rules across them.

Why kobako exists is in [Intent](intent.md). Which parts can be your own is in [Assembly Levels](guides/assembly-levels.md).

## The Problem

kobako runs an untrusted script inside a Ruby or Rust process. A WebAssembly engine already keeps the script's memory apart. Three needs remain, and they shape every part:

1. The script needs files and a network, yet may touch only what the Host App grants. No engine knows those grants, so kobako answers these calls itself.
2. Host and script need to call each other. No engine knows that protocol, so kobako defines one.
3. The Ruby gem, the engine, and the script's language should each be replaceable. So the parts meet only at fixed interfaces.

## The Whole Path

One run passes through four parts:

```
┌──────────────┐ starts a run ┌─────────────┐   runs   ┌──────────────┐
│ Frontend (a) │─────────────▶│ Wasm Driver │─────────▶│ Guest Binary │
└──────────────┘              └──────┬──────┘          │ (b)          │
        ▲                            │ asks            └──────────────┘
        │ calls services             ▼
        │                     ┌────────────────┐
        └─────────────────────│ kobako-runtime │
                              └────────────────┘
```

- (a) The Ruby gem, `lib/` and `ext/`, or the Rust SDK.
- (b) `kobako.wasm`, which holds mruby and runs the script.

When the script opens a file, connects out, or calls a service, the Wasm Driver receives the call. It only translates: `kobako-runtime` decides the answer, and calls the Host App's service through the frontend.

So these answers are the same whichever engine or frontend is in use. The engine still supplies clocks, entropy, arguments, and environment variables, since kobako's grants do not change those. [Isolation](isolation/README.md) explains where the line runs.

The Wasm Driver kobako brings by default is `kobako-wasmtime`, for the wasmtime engine. Where a Wasm Driver stands in the WASI ecosystem, and why there, is in [Isolation](isolation/README.md#replacement-layers).

## Layers

Each part builds on those beneath it. Host and guest share only the bottom one.

```
 HOST                                    GUEST (wasm)

┌──────────┐
│ lib/     │                            ┌──────────────┐
└────┬─────┘                            │ kobako-wasm  │
     ▼                                  └──────┬───────┘
┌──────────┐     ┌──────────┐                  ▼
│ ext/     │     │ kobako   │           ┌──────────────┐
└──┬────┬──┘     └──┬────┬──┘           │ kobako-mruby │
   │    ▼           ▼    │              └──────┬───────┘
   │  ┌───────────────┐  │                     ▼
   │  │ Driver (a)    │  │              ┌──────────────┐
   │  └───────┬───────┘  │              │ kobako-core  │
   ▼          ▼          ▼              └──────┬───────┘
┌────────────────────────────┐                 │
│ kobako-runtime             │                 │
└─────────────┬──────────────┘                 │
              ▼                                ▼
┌─────────────────────────────────────────────────────┐
│ kobako-transport                                    │
└─────────────────────────────────────────────────────┘
```

- (a) `kobako-wasmtime` by default. The Rust SDK also builds without it, for a Wasm Driver of your own; the Ruby gem always uses it.

`kobako-codec` stands beside `kobako-transport`, for whichever part turns values into bytes.

## Part Ownership

Each part owns one concern, and may depend only on the kobako parts in the last column.

| Part | Owns | May use |
|---|---|---|
| `kobako-transport` | the messages host and guest exchange | nothing |
| `kobako-codec` | how values become bytes: MessagePack | transport |
| `kobako-runtime` | every answer the guest sees: files, network, limits, traces | transport |
| `kobako-wasmtime` | the default Wasm Driver, for wasmtime | runtime, transport |
| `kobako` | the Rust SDK | transport, runtime; wasmtime and codec *(optional)* |
| `ext/` | the bridge between Ruby and the Rust crates | runtime, transport, codec, wasmtime |
| `lib/` | the Ruby gem | `ext/` |
| `kobako-core` | the guest's side of the protocol | transport |
| `kobako-mruby` | running mruby as the guest | core, transport; codec *(optional)* |
| `kobako-io`, `-regexp`, `-json` | Ruby classes for the script | nothing |
| `kobako-wasm` | the Guest Binary the gem ships | core, mruby, io; regexp and json *(optional)* |
| `kobako-baker` | starting mruby at build time, so a run need not | transport |
| `kobako-parity` | the check that both frontends agree | `kobako`, codec |

The host's crates are in `crates/` and the guest's in `wasm/`. They are separate Cargo workspaces, so neither side's dependencies reach the other. Only `kobako-wasmtime` may use `wasmtime-wasi`. The tiers inside `lib/` are in the comment atop `lib/kobako.rb`.

## Fixed Pillar

Everything can be replaced but `kobako-transport`. It is the one thing a host and a guest must agree on, so it depends on nothing, third-party crates included.

```
┌─ Envelope ─────────────────────────────┐
│ routing, outcome                       │
│ ┌─ payload ──────────────────────────┐ │
│ │ values, read by a Codec            │ │
│ └────────────────────────────────────┘ │
└────────────────────────────────────────┘
```

A payload stays closed until it reaches a Codec. So a Codec can be swapped without changing the protocol. [Wire](wire/README.md) describes the messages.

### Replaceable Parts

| To replace | Implement | Keep |
|---|---|---|
| the engine | `Runtime`, in a Wasm Driver of your own | `kobako-runtime` |
| the script's language | `Guest`, over `kobako-core` | `kobako-core` |
| the frontend | a caller of `Runtime` | `kobako-runtime` |
| a filesystem, the network stack, the resolver | that part's trait | the rules above it |

Between them pass typed messages and closed payloads, never encoded Envelope bytes. A change to the encoding therefore stays inside `kobako-transport` and the two ends that use it.

An engine may lack something, such as a frozen clock. Its Wasm Driver then says so, and the frontend refuses to build a sandbox that asks for it. kobako never makes up for it silently.

## Invariants

Each rule names what must never exist, so one counterexample is a defect.

| Never | Or else |
|---|---|
| a dependency against Part Ownership | parts can no longer be replaced alone |
| a Codec that `kobako-transport`, `-core`, or `-mruby` brings by default | whoever writes a Codec must take ours |
| a Codec or an engine that `kobako` cannot build without | a Rust user must take ours |
| an answer decided in the Wasm Driver, past its own entry checks | another engine would answer the script otherwise |
| a call that succeeds where POSIX refuses it | a script gets past a check |
| a Ruby frame on a stack holding the guest's Wasm frames | an exception would jump over them |
| magnus beneath `kobako-wasmtime` | code without the GVL could touch a Ruby value |
| guest code that a build without mruby leaves out | a check passes without compiling it |
| a cycle between locks, or between what runs wait for | two runs wait for each other |
| a source comment citing a document | the comment goes stale when the document moves |

`rake crates:graph` and `rake wasm:graph` check the dependencies. The models of [locking](locking/README.md) and [resources](resources/README.md) check the cycles.

### Core Size

`kobako-runtime` stays small, and a full feature plugs into it as a replaceable part. Ask these before adding to it:

1. Does every assembly need it? If not, it belongs in a part of its own.
2. Which guarantee needs it? Name that guarantee where the code is.
3. Does it bring a crate? Take one that does one thing, brings no async runtime, and works on every platform.

## Baselines

When two sources disagree on what a call should do, the earlier one wins:

1. Security. It may refuse more, and never succeeds differently.
2. The newest WASI contract. The guest speaks nothing else, and older versions adapt to it.
3. The reference of the layer, below.
4. A scenario in the [specification](spec/). It records each place where 1 or 2 makes kobako differ from 3.

[Convention](process/convention.md) shows how to apply them while writing code.

### Layer References

| Layer | Follows |
|---|---|
| files, in `vfs` | Linux, in behavior and logic |
| a filesystem's own content | the specification |
| sockets | Linux |
| the network stack, the resolver, HTTP, rules | see [Network](network/README.md#references) |
| the WASI calls | the WIT; where it leaves room, `wasmtime-wasi` |
| the script's Ruby | CRuby 3.4 on Linux; mruby in its messages |
| `Regexp` | CRuby, as close as is practical |
| the two frontends | [each other](process/parity.md) |
| the gem's errors for a wrong call | CRuby's core classes |

Linux means its latest stable release. A WASI answer is decided as Linux would, and crosses as the error code the WIT gives it. It must also pass wasi-testsuite.

## Contexts

A Context is an area with its own words. One word may mean two things in two Contexts, so judge a name inside its own. The [glossary](spec/glossary.md) has a section for each.

| Context | Owns | Read |
|---|---|---|
| Host | a sandbox's life, what a script may call, how failures reach the Host App | [Security](guides/security.md), [Parity](process/parity.md) |
| Wire | messages, Codecs | [Wire](wire/README.md) |
| Isolation | the engine, the Wasm Driver, the profile | [Isolation](isolation/README.md) |
| Filesystem | mounts, policies, the VFS | [Filesystem](filesystem/README.md) |
| Network | egress entries, sockets, HTTP | [Network](network/README.md) |

The guest has no Context. It uses shared words, the Wire's, or CRuby's.

A word crosses into another Context only where an interface translates it. Files and network both reach Isolation as a `Grant`. A new kind of access joins the same way, as one more Context.

### Shared Concerns

Three subjects run across every Context.

| Subject | Read |
|---|---|
| the order of locks | [Locking](locking/README.md) |
| how runs share one process | [Resources](resources/README.md) |
| what a run records of itself | [Observability](observability/README.md) |
