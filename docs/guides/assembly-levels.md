# Assembly Levels

kobako is made of parts, and you can own as few or as many as you like. This page helps you pick a starting point.

Each level lets you change more, and is more work for you to keep.

## Choose a Level

Find the first row that covers what you need:

| You want to | Start from |
|---|---|
| run Ruby scripts from a Ruby app | [the gem](#the-gem) |
| give scripts new classes, or run another language | [your guest](#your-guest) |
| write the host in Rust, or use your own data format | [the Rust SDK](#the-rust-sdk) |
| write the host in another language, or design its API | [your frontend](#your-frontend) |

## Part Ownership

Whichever level you take, the same two crates are underneath:

```
 The Gem ─────────┐
 Your Guest ──────┤     ┌──────────────────────────────────┐
 The Rust SDK ────┼────▶│ kobako-runtime, kobako-transport │
 Your Frontend ───┘     └──────────────────────────────────┘
```

They hold the messages between the two sides, and the rules on what a script may do. So a script is held to the same rules at every level.

The parts above them are what you replace:

| Level | You write | You may replace | Fixed |
|---|---|---|---|
| The Gem | Ruby | | guest, codec, engine |
| Your Guest | Ruby, and a guest | | codec, engine |
| The Rust SDK | Rust | guest, codec, engine | how services and runs look |
| Your Frontend | the whole host | guest, codec, engine | nothing more |

What you do not replace is kobako's default: MessagePack as the codec, and wasmtime as the engine.

## The Gem

Install `kobako` and write Ruby. Services, mounts, and network rules need nothing more:

```ruby
sandbox = Kobako::Sandbox.new
```

If scripts need Regexp or JSON, a [prebuilt variant](variants.md) adds them without a build of your own.

## Your Guest

Build a guest binary, and load it from the same gem:

```ruby
sandbox = Kobako::Sandbox.new(wasm_path: "my_guest.wasm")
```

Your guest may add classes to mruby, or [run another language](../../examples/quickjs/). To run a finished program instead of scripts, see [Commands](commands.md).

It must speak MessagePack, since the Ruby gem does. For another format, go on to the Rust SDK.

Next: [Add a Gem](customization.md#add-a-gem) or [Replace the Guest](customization.md#replace-the-guest).

## The Rust SDK

The `kobako` crate gives a Rust host [the same model](../../examples/plugin-rs/) as the gem: services, handles, and runs. Here you can also replace two parts the gem has fixed:

| Part | How |
|---|---|
| codec | build without the `msgpack` feature, with [a guest that matches](../../examples/fixed-schema-rs/) |
| engine | give `Sandbox::with_runtime` a Wasm Driver of your own |

The model itself is fixed. If services and handles do not suit you, write your own frontend.

Next: [Change the Codec](customization.md#change-the-codec) or [Bring an Engine](customization.md#bring-an-engine).

## Your Frontend

Use `kobako-runtime` and `kobako-transport` directly, and [build the host yourself](../../examples/wire-rs/). The Ruby gem is made this way. You then own everything your users see:

1. Bind objects, and find the one each call is for.
2. Turn values into bytes, and back.
3. Raise a failed run as an error of your language.

Next: the [Architecture](../architecture.md), then the [wire](../wire/README.md).

## Stability

Some of these parts are not settled yet:

| You build on | Expect |
|---|---|
| the gem, a guest, the Rust SDK | [stable names](customization.md#compatibility) |
| an engine or a frontend of your own | experimental: any release may change it |
