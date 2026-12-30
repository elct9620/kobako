# Wire

The wire is every message the host and a guest binary exchange during a run. Read this before you change one.

The exact bytes are in the [functions](abi.md) that carry a message, its [Envelope](envelope.md), and the [MessagePack payload](payload-msgpack.md) inside.

## The Problem

A script calls `MyService::KV.get("k")`, and the method runs in another program. Three needs shape the messages that carry this:

1. The host cannot trust the bytes, since a hostile guest may write any.
2. Host and guest may be in different languages, with values the other cannot read.
3. Someone may build a guest today and run it on a later kobako.

## Two Layers

So each message has two layers:

```
┌─ Envelope ─────────────────────────────┐
│ routing, outcome                       │
│ ┌─ payload ──────────────────────────┐ │
│ │ values                             │ │
│ └────────────────────────────────────┘ │
└────────────────────────────────────────┘
```

| Layer | Answers | Code |
|---|---|---|
| Envelope | which method, on what, and did it work | `kobako-transport`, shared by both sides |
| payload | with which values | a Codec, one on each side |

The Envelope is a fixed list of fields. It never nests, so hostile bytes cannot make its reader run deep. A payload may nest, so its Codec sets a limit.

The host can refuse a call without reading its payload. And since the Envelope never looks inside, a [Codec of your own](../guides/customization.md#change-the-codec) changes nothing else.

## One Call

Here is how the script's `get("k")` travels, when the service also yields to a block:

```
 guest                              host
   │  Call: MyService::KV, get, "k"   │
   │─────────────────────────────────▶│ the method runs
   │  Yield Call: frame 0, args       │
   │◀─────────────────────────────────│ it yields
   │  Yield Reply: the block's value  │
   │─────────────────────────────────▶│
   │  Reply: ok, or a Fault           │
   │◀─────────────────────────────────│ it returns
```

1. The guest writes the arguments with its Codec, puts them in a `Call`, and stops until the answer comes.
2. The host reads the target and the method, and refuses with a `Fault` if the script may not call it.
3. It reads the arguments and runs the method.
4. If the method yields, the host calls back into the guest. The block stays in the guest, so the message only says which open call it belongs to.
5. The host answers `ok` with a value, or a `Fault` with a kind and a message. A `Fault` is not a payload, so any guest can read it.

A block's `break` crosses as a message with no value: the guest kept the value, and knows where to go on.

## All Messages

Every request gets exactly one answer:

| Request | From | Answer |
|---|---|---|
| eval, run, main | host | Outcome |
| compile | host | Compile Reply |
| Call | guest | Reply |
| Yield Call | host | Yield Reply |
| Span Entry, Span Exit | guest | ok |

Flags, bound paths, and snippets reach the guest before any of these, in the Preamble.

## Capability Handle

A host object that is no plain value, such as a session, crosses as a number called a Handle. The script can call its methods or pass it back, and nothing more.

| A Handle | Is |
|---|---|
| ID | `1` to `0x7fff_ffff`; `0` is never valid |
| lives | until its run ends, as each run has a table of its own |
| most in one run | 1,000,000; needing another raises `Kobako::HandleExhaustedError` |

So a script that invents a number reaches an object it already had, or nothing.

## Growth

A newer side must not break an older one. These may be added at any time, because an older reader knows what to do:

| You add | An older reader |
|---|---|
| a request | answers that it does not support it |
| a kind of `Fault` | reads it as `undefined` |
| a field at the end of a `Fault` | skips it |
| a kind of Preamble record, or a flag | skips it, or refuses the run if marked critical |

Any other change needs a new [ABI version](abi.md#abi-version), and every guest must be built again.

## Rules

1. Never decode a payload to route a message. Otherwise a guest with another Codec stops working.
2. Never trust a length. Compare it with the [message cap](envelope.md#message-bounds) before allocating, or a script fills the host's memory.
3. Refuse a message with bytes left over, except where Growth allows them. Otherwise two sides that disagree go on with wrong values.
4. Keep the host's backtraces and paths out of a `Fault`. It goes to code you do not trust.
5. Never give a used tag a new meaning. An older guest would read it as the old one.

## Consistency Guarantee

Code that checks itself proves nothing, so each layer is compared with something else:

| Layer | Written | Compared with |
|---|---|---|
| Envelope | once, in Rust | bytes copied by hand from [`envelope.md`](envelope.md) |
| MessagePack | twice, in Ruby and Rust | each other, on the same values |

So when you change the Envelope, write the expected bytes in the test from the document. Taking them from the code's own constants would always pass.

## Code Map

| To change | Start at |
|---|---|
| a message's fields | `crates/kobako-transport/src/envelope/` |
| the functions that carry it | `crates/kobako-transport/src/abi.rs` |
| how the host reads and answers | `crates/kobako-runtime/src/endpoint.rs` |
| how the guest does | `wasm/kobako-core/src/guest.rs`, `proxy.rs` |
| MessagePack in Rust | `crates/kobako-codec/src/msgpack/` |
| MessagePack in Ruby | `lib/kobako/codec/` |
| how a call finds a Ruby method | `lib/kobako/transport/dispatcher.rb` |

[`wire-rs`](../../examples/wire-rs) is a small host built on these messages alone.
