# Wire-symmetric payload peers

The payload types both Codec implementations carry. Each is registered on both
sides so neither peer can drop or reshape its half alone.

The round-trip fuzz holds what the bytes are. The behavior specification holds
that both peers carry the same set. This holds that each peer still answers for
them.

The guest-side traits stay open, so a schema built on this codec implements
them for its own documents.

## Includes

- `crates/kobako-codec/src/msgpack/codec/decoder.rs`
- `crates/kobako-codec/src/msgpack/codec/encoder.rs`

## `Encode`

A payload document that writes itself to an Encoder.

```rust
pub trait Encode {}
```

## `Encode::encode`

Write the document to what an Encoder has written.

```rust
pub trait Encode {
    fn encode(&self, encoder: &mut Encoder) -> Result<(), Error>;
}
```

## `Decode`

A payload document that reads itself back from a Decoder.

```rust
pub trait Decode {}
```

## `Decode::decode`

Read a document from the next value a Decoder holds.

```rust
pub trait Decode {
    fn decode(decoder: &mut Decoder<'_>) -> Result<Self, Error>;
}
```

## `to_vec`

The codec's bytes for a payload document.

```rust
pub fn to_vec<T: Encode + ?Sized>(value: &T) -> Result<Vec<u8>, Error> {}
```

## `from_slice`

The one payload document the codec's bytes hold, refusing any bytes after it.

```rust
pub fn from_slice<T: Decode>(bytes: &[u8]) -> Result<T, Error> {}
```
