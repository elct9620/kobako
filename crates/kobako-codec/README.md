# kobako-codec

The payload codecs for [kobako](https://github.com/elct9620/kobako), an
in-process Wasm sandbox for running untrusted mruby scripts from Ruby.

kobako's wire has two layers. The Envelope routes a message and
attributes its outcome — the fixed half, living in
[kobako-transport](https://crates.io/crates/kobako-transport). What rides
inside an envelope's opaque `payload` field is the replaceable half, and
this crate holds it, one namespace per schema.

| Module | What it carries |
|---|---|
| `msgpack` | the default schema, on by default |
| `msgpack::codec` | the MessagePack wire codec over a closed 11-entry type set |

Each endpoint reads and writes its own objects one value at a time, as the
kobako SDK's `msgpack::Value` does.

Two of the codec's 11 types are ext codes. The codec is byte-for-byte
symmetric with the host gem's independent Ruby codec, which bidirectional
round-trip fuzz in the kobako repository establishes.

Two endpoints that agree on another schema carry none of this crate; the
envelope, the ABI, and the version are unchanged by that substitution.
Free of mruby, wasmtime, and any guest-bound ABI, so it compiles on
every target.

## Usage

Add the crate, then write a payload value by value and read one into your
own objects through a `Visitor`.

```toml
[dependencies]
kobako-codec = "0.24.0" # x-release-please-version
```

```rust
use kobako_codec::msgpack::{Decoder, Encoder};

// A Call's `[[42], {force: true}]`.
let mut encoder = Encoder::new();
encoder.write_array_len(2)?;
encoder.write_array_len(1)?;
encoder.write_sint(42)?;
encoder.write_map_len(1)?;
encoder.write_sym("force")?;
encoder.write_bool(true)?;
let payload = encoder.into_bytes();

// `MyVisitor` implements `Visitor`, making this endpoint's own objects.
let mut decoder = Decoder::new(&payload_from_the_wire);
let decoded = decoder.read(MyVisitor)?;
decoder.end()?;
```

## License

Licensed under [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0).
