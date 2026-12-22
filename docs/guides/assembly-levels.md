# Assembly Levels

kobako is assembled from parts, and you choose how many of them are yours.
This document maps four levels. Each widens what is yours and costs more to stand on.
Find the one that varies what you need varied, and stop there.

Read this before [`customization.md`](customization.md).
This one tells you which interfaces you will meet; that one names each and what kobako promises in return.
What implementing a trait obliges is in that trait's rustdoc.

| Document | Answers |
|---|---|
| [`variants.md`](variants.md) | what we ship |
| this one | which level to stand on |
| [`customization.md`](customization.md) | which interfaces that level exposes, and what kobako promises for each |

## The Ladder

Each level names what you depend on, and all four stand on the same fixed pillar.

```
 what you name

 L1  gem "kobako" + data/kobako.wasm ------+
 L2  gem "kobako" + your guest ------------+
 L3  the kobako crate ---------------------+
 L4  kobako-transport + kobako-runtime ----+
                                           |
                                           v
                                +--------------------+
                                |  kobako-transport  | (a)
                                |  the Envelope      |
                                |  the ABI's values  |
                                +--------------------+
```

- (a) The fixed pillar depends on nothing, and every level depends on it. It is the same in every assembly, which is what makes the parts interchangeable at all.

## Level Ownership

These two tables show what is yours at each level, guest side first.

| | capability gems | invocation flows | guest language |
|---|---|---|---|
| L1 | `kobako-io` | the `MrbGuest` flows | mruby |
| L2 | yours | yours | yours |
| L3 | yours | yours | yours |
| L4 | yours | yours | yours |

| | Codec | Engine | Frontend |
|---|---|---|---|
| L1 | MessagePack | wasmtime | the Ruby gem |
| L2 | MessagePack ⚠ | wasmtime | the Ruby gem |
| L3 | yours | yours, experimental | the Rust SDK's ⚠ |
| L4 | yours | yours, experimental | yours, experimental |

The ⚠ cells are the traps: the freedom looks available from where you stand, and is not.
An experimental cell is open to you but promised nothing, while kobako builds its own WASI host layer.
The other fixed cells surprise nobody: you picked the Ruby gem, so you get its engine.

## L1 Bundled Assembly

L1 is `gem "kobako"` and the `data/kobako.wasm` it ships, with every part chosen for you but one.
The profile is yours to lower, and it defaults to hermetic.

| Part | Choice |
|---|---|
| Codec | MessagePack |
| capability | `kobako-io` only |
| Profile | hermetic by default; `profile: :permissive` lets a wait take host time |
| Engine | wasmtime |
| invocation flows | the provided `MrbGuest` flows |

A downloadable variant adds Regexp or JSON ([`variants.md`](variants.md)) and keeps you here.
A variant is a different artifact, not a different level.

## L2 Custom Guest

At L2 you build a guest binary of your own, and the Ruby gem drives it unchanged.

| Option | What you build |
|---|---|
| mruby | a leaf shell over `kobako-mruby` naming the `beni::Gem` set scripts may reach |
| mruby, other flows | the same shell, replacing an `MrbGuest` flow you do not want |
| another interpreter | any artifact that satisfies the ABI |
| a program | any WASI command, run through `#open` ([Commands](commands.md)) |

An interpreter you build speaks what the gem speaks, so the gem drives it with every verb.
Build the shell as a `cdylib` for `wasm32-wasip2`, then bake its boot state with `kobako-baker input.wasm output.wasm`.
The shipped shell, `wasm/kobako-wasm/src/guest.rs`, is a working one to start from.
[`quickjs`](../../examples/quickjs) is another interpreter: a JavaScript guest the gem drives unchanged.

The codec is not yours here ⚠.
A guest shell names its codec on `MrbGuest::Codec`, so the freedom looks available.
The Ruby frontend has no matching seam: it speaks MessagePack directly.
A guest answering in anything else has nothing to answer to, so your own codec means L3.

## L3 Rust Host

At L3 the `kobako` crate, the Rust SDK, is a second frontend over the same Wasm driver, and every part below it is yours.

| Part | How you pick it |
|---|---|
| Codec | build without the `msgpack` feature; each payload position is bytes you own |
| guest | any artifact satisfying the ABI, in any language |
| Engine | anything satisfying the `kobako-runtime` contract, via `Sandbox::with_runtime` |

The host model is the Rust SDK's ⚠.
Services bind at constant paths, and handles are minted per invocation.
Extensions compose over preload and bind, and registration seals at the first invocation.
That shape is what the Rust SDK is, the same one the Ruby gem has.
Both frontends are held to the same behavior ([`parity.md`](../process/parity.md)), so a different host model means L4.
[`plugin-rs`](../../examples/plugin-rs) is a host on the SDK, and [`fixed-schema-rs`](../../examples/fixed-schema-rs) replaces the payload schema with protobuf.

## L4 Custom Frontend

At L4 you compose `kobako-transport` and `kobako-runtime` directly and write the host model you want.

| You inherit | You owe |
|---|---|
| the envelope and the ABI | everything above them |

This is not an exotic path: kobako's own Ruby gem is an L4 assembly, as is any host not written in Rust.
The gem stands on the same Wasm driver as the Rust SDK without going through it.
[`wire-rs`](../../examples/wire-rs) assembles a host by hand on `kobako-wasmtime`, `kobako-runtime`, `kobako-transport`, and `kobako-codec`.

## Further Reading

Pick the next document by where this one left you.

| You are heading for | Read |
|---|---|
| L1, with a capability the default lacks | [`variants.md`](variants.md) |
| L2 or beyond | [`customization.md`](customization.md), the seams and what kobako promises for each |
| how the parts fit around the fixed pillar | [`architecture.md`](../architecture.md) |
| the wire itself | [`wire/`](../wire/README.md), starting from its overview |
| what the sandbox does and does not defend | [`security.md`](security.md) |
