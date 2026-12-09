# Wire

The wire is every message between the host and the Guest Binary during an Invocation. Both sides implement it independently, and a kobako release ships exactly one version of it.

| Document | Holds |
|----------|-------|
| this one | the two layers, overlays, transport roles, growth, Handles, consistency |
| [`abi.md`](abi.md) | the ABI surface and its version |
| [`envelope.md`](envelope.md) | each message's fields, meaning, and bytes |
| [`payload-msgpack.md`](payload-msgpack.md) | the default payload codec |

---

## Two Layers

Every message is an Envelope around an opaque payload. The Envelope carries what routing and attribution need, so a side reaches those decisions without decoding a payload byte.

```
+--------------- Envelope ---------------+
| envelope fields  |  payload (opaque)   |
+------------------+----------+----------+
                              |
                              v
                            Codec
```

| Layer | Carries | Read by | Implemented in |
|-------|---------|---------|----------------|
| Envelope | routing, ok-versus-fault, attribution | every side | `kobako-transport`, shared |
| Codec | what the resolved method consumes | the two endpoints | `lib/kobako/` and `kobako-codec` |

The Codec is therefore replaceable, and a routing-only endpoint needs none. MessagePack is the default, not the only one; a Codec swap changes neither the ABI nor the Envelope. `rake crates:graph` and `rake wasm:graph` check that each codec-free tier builds without one. What a replacement Codec owes is in [`customization.md`](../guides/customization.md) § Codec Obligations.

### Codec Overlays

An overlay is how one endpoint's Codec speaks to its own objects. It decodes a payload into them, wraps one back out, and reaches a bound object. It lives where that endpoint's objects live.

| Endpoint | Codec implementation | Overlay |
|---|---|---|
| Ruby gem | `lib/kobako/{codec,payload}/`, a second implementation | the same files, `lib/kobako/transport/`, `lib/kobako/context.rb` |
| Rust SDK | `kobako-codec` | `kobako`'s `msgpack` module |
| mruby guest | `kobako-codec` | `kobako-mruby`'s `msgpack` module |
| `ext/` | none | none |

A Codec defines the seam an overlay builds through, as serde's `Deserializer` drives a `Visitor`. The Codec keeps the framing and the bounds, and each overlay makes its own objects from the values it is handed.

The Ruby gem writes its Codec itself, so its overlay sits beside it. The transport and the context decode a payload and restore its Handles through the Handle walk. `ext/` holds no objects to bind a Codec to. A Codec kobako does not ship places its overlay wherever its objects live, even outside this repository. An overlay belongs to the wire, unlike the Filesystem's Overlay.

---

## Transport Role

Every exchange is one request answered by one answer, and the request decides which answer. Who sends first depends on the request, not on which side is host or guest.

| Request | Sent by | Answered by | Scope |
|---------|---------|-------------|-------|
| eval, run, main | host | an Outcome | starts an Invocation |
| compile | host | a Compile Reply | compiles the Snippets |
| Call | Guest Binary (`Kobako::Proxy`) | a Reply from the host | inside the same import call frame |
| Yield Call | host | a Yield Reply | only to re-enter a Block |
| Span Entry, Span Exit | Guest Binary (`Kobako.instrument`) | an ok from the host | inside the same import call frame |

Wasm linear memory carries every message, the Preamble included, which the guest takes through an import (→ [`abi.md`](abi.md) § Invocation inputs); the carrier is an implementation note. Every round-trip is synchronous. To guest code, a Service call is an ordinary call that completes before the next line.

---

## Growth

ABI names, return conventions, and the byte values in either layer change only with an ABI version increment (→ [`abi.md`](abi.md) § ABI Version). Four kinds of growth are not such a change, because a reader answers what it predates instead of refusing it.

| Growth | What a reader that predates it does |
|--------|-------------------------------------|
| a Fault or Unsupported field or kind | degrades it (→ [`envelope.md`](envelope.md) § Fault) |
| a request tag | answers it as unsupported (→ [`envelope.md`](envelope.md) § Unknown Tags) |
| a Preamble record kind | skips or refuses it as its sender marked (→ [`envelope.md`](envelope.md) § Preamble) |
| a Flag name | skips or refuses it as its record is marked (→ [`envelope.md`](envelope.md) § Preamble Records) |

Any other growth is an ABI change. Every other body refuses trailing bytes, every other closed set refuses a value it predates, and a reader refuses an answer arm it predates.

---

## Capability Handle

A Capability Handle is an opaque token for a stateful Ruby object the wire cannot represent, such as a session or a `StringIO`.

| Property | Contract |
|----------|----------|
| Opaque | the guest can only pass it back or call methods on it |
| Host-allocated | minted for a stateful Service answer or `#run` argument |
| Scoped to one invocation | each invocation mints its own table |
| Not constructible | no guest API turns an integer into one; a Host App's value arguments refuse one |
| ID range | `1` to `0x7fff_ffff`; `0` is the invalid sentinel |
| Exhaustion | past 1,000,000 in one invocation raises `Kobako::HandleExhaustedError` |

A Host App hands over host objects, and the invocation's table mints their Handles. A payload spelled in a Host App's own schema carries only the ids that table issued it. [transport-dispatch](../spec/behavior/transport-dispatch.md) and [transport-boundary](../spec/behavior/transport-boundary.md) hold how each property behaves.

### Handle Lifetime

Every minted ID reaches the guest in the message that minted it. That holds because of the table's lifetime:

1. Each invocation mints a fresh table.
2. Its IDs ascend from 1.
3. The table is discarded when the invocation ends, with any undelivered IDs.

An opaque payload can therefore carry Handle IDs safely. Under a foreign codec a guest can write any integer as an ID, and still reaches only an object it already holds, or nothing.

---

## Consistency Guarantee

Each layer is held to a second source not derived from its implementation, so no implementation defines its own correctness. A failure at either layer is a wire regression that blocks release.

| Layer | Implementations | Second source |
|-------|-----------------|---------------|
| Envelope | one, shared by both sides | [`envelope.md`](envelope.md) |
| Codec | two, Ruby and Rust | each other |

The split follows where ambiguity lives. Two languages disagree about types, so the payload earns a second implementation. The envelope is a few routing fields every assembly composes against, so one definition held to its layout document is the guarantee.

### Envelope Vectors

Golden vectors spell each discriminant as the literal byte [`envelope.md`](envelope.md) fixes. A vector copied from the encoder's constant would only restate the implementation.

```
envelope.md --hand-derived--> golden vector <--compared-- kobako-transport
```

### Payload Peers

The two codecs cannot share source: the gem's must load without a native extension, and a `wasm32-wasip1` guest cannot embed Ruby. Each guarantee below is held where it can be observed.

| Guarantee | Held by |
|-----------|---------|
| both peers write the same bytes for a value | a cross-language round-trip |
| both peers carry the same set of payload types | the payload oracle |
| each peer encodes and decodes a registered type | `sumi verify` |
| a value through the real Guest Binary survives | the guest value fuzz |
| past the nesting bound or on a cycle, a clean failure, never a trap | unit and e2e tests |

A payload type is registered on both peers in [`spec/contract/wire.md`](../spec/contract/wire.md), and [payload encoding](../spec/behavior/payload-encoding.md) promises both carry the same set. A guest type left out of the table the guest dispatches by stays outside every check.

### Peer Idiom

The contract fixes wire positions, not spellings. These stay each language's own.

| Left to each peer | Example |
|-------------------|---------|
| field names inside a type | Ruby keyword versus Rust field |
| success and failure | a value on the guest, return-or-raise on the host |
