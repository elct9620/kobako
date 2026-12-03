# MessagePack Codec

What a Codec author or an overlay builds on when it speaks the MessagePack
Codec. It covers the values the Codec carries and the reader and writer for
them.
Which values both peers carry is the payload peers' to hold.

## Includes

- `crates/kobako-codec/src/msgpack/codec.rs`
- `crates/kobako-codec/src/msgpack/codec/decoder.rs`
- `crates/kobako-codec/src/msgpack/codec/encoder.rs`
- `crates/kobako-codec/src/msgpack/codec/value.rs`
- `crates/kobako-codec/src/msgpack/payload.rs`

## `Value`

One value of the MessagePack Codec, restricted to the types it carries.

```rust
pub enum Value {}
```

## `Encoder`

Writes values into the Codec's bytes.

```rust
pub struct Encoder {}
```

## `Encoder::new`

A writer with nothing written yet.

```rust
impl Encoder {
    pub fn new() -> Self {}
}
```

## `Encoder::encode`

Write one value to its bytes.

```rust
impl Encoder {
    pub fn encode(value: &Value) -> Result<Vec<u8>, Error> {}
}
```

## `Encoder::write_value`

Append one value to what is written so far.

```rust
impl Encoder {
    pub fn write_value(&mut self, value: &Value) -> Result<(), Error> {}
}
```

## `Encoder::into_bytes`

The bytes written so far.

```rust
impl Encoder {
    pub fn into_bytes(self) -> Vec<u8> {}
}
```

## `Decoder`

Reads values back out of the Codec's bytes.

```rust
pub struct Decoder {}
```

## `Decoder::new`

A reader at the start of the given bytes.

```rust
impl<'a> Decoder<'a> {
    pub fn new(input: &'a [u8]) -> Self {}
}
```

## `Decoder::position`

How far into the bytes the reader is.

```rust
impl<'a> Decoder<'a> {
    pub fn position(&self) -> usize {}
}
```

## `Decoder::is_at_end`

Whether every byte has been read.

```rust
impl<'a> Decoder<'a> {
    pub fn is_at_end(&self) -> bool {}
}
```

## `Decoder::read_value`

Read the next value.

```rust
impl<'a> Decoder<'a> {
    pub fn read_value(&mut self) -> Result<Value, Error> {}
}
```

## `Decoder::read_sole_value`

Read the one value the bytes hold, refusing any bytes after it.

```rust
impl<'a> Decoder<'a> {
    pub fn read_sole_value(&mut self) -> Result<Value, Error> {}
}
```

## `Decoder::with_value_budget`

Refuse to read more values in all than a value budget allows, or read without one.

```rust
impl<'a> Decoder<'a> {
    pub fn with_value_budget(self, budget: Option<usize>) -> Self {}
}
```

## `Build`

What a read makes of each value, so an endpoint builds its own objects
straight from the bytes.

```rust
pub trait Build {}
```

## `Decoder::read_into`

Read the next value into what a `Build` makes of it.

```rust
impl<'a> Decoder<'a> {
    pub fn read_into<B: Build>(&mut self, build: &mut B) -> Result<B::Value, Error> {}
}
```

## `Decoder::read_sole_into`

Read the one value the bytes hold into what a `Build` makes of it,
refusing any bytes after it.

```rust
impl<'a> Decoder<'a> {
    pub fn read_sole_into<B: Build>(&mut self, build: &mut B) -> Result<B::Value, Error> {}
}
```

## `Decoder::read_sole_items_into`

Read the one array the bytes hold, building each element and no array.

```rust
impl<'a> Decoder<'a> {
    pub fn read_sole_items_into<B: Build>(&mut self, build: &mut B) -> Result<Vec<B::Value>, Error> {}
}
```

## `Encoder::write_nil`

Append nil.

```rust
impl Encoder {
    pub fn write_nil(&mut self) -> Result<(), Error> {}
}
```

## `Encoder::write_bool`

Append a boolean.

```rust
impl Encoder {
    pub fn write_bool(&mut self, value: bool) -> Result<(), Error> {}
}
```

## `Encoder::write_int`

Append a signed integer.

```rust
impl Encoder {
    pub fn write_int(&mut self, value: i64) -> Result<(), Error> {}
}
```

## `Encoder::write_uint`

Append an unsigned integer.

```rust
impl Encoder {
    pub fn write_uint(&mut self, value: u64) -> Result<(), Error> {}
}
```

## `Encoder::write_float`

Append a float.

```rust
impl Encoder {
    pub fn write_float(&mut self, value: f64) -> Result<(), Error> {}
}
```

## `Encoder::write_str`

Append a string of text.

```rust
impl Encoder {
    pub fn write_str(&mut self, text: &str) -> Result<(), Error> {}
}
```

## `Encoder::write_bin`

Append a byte string.

```rust
impl Encoder {
    pub fn write_bin(&mut self, bytes: &[u8]) -> Result<(), Error> {}
}
```

## `Encoder::write_array_len`

Open an array that the next values written fill.

```rust
impl Encoder {
    pub fn write_array_len(&mut self, len: usize) -> Result<(), Error> {}
}
```

## `Encoder::write_map_len`

Open a map that the next keys and values written fill.

```rust
impl Encoder {
    pub fn write_map_len(&mut self, len: usize) -> Result<(), Error> {}
}
```

## `Encoder::write_sym`

Append a Symbol by its name.

```rust
impl Encoder {
    pub fn write_sym(&mut self, name: &str) -> Result<(), Error> {}
}
```

## `Encoder::write_handle`

Append a Handle by its id.

```rust
impl Encoder {
    pub fn write_handle(&mut self, id: u32) -> Result<(), Error> {}
}
```

## `Arguments::new`

A Run's or a Call's positional and keyword arguments, kept apart.

```rust
impl Arguments {
    pub fn new(args: Vec<Value>, kwargs: Vec<(String, Value)>) -> Self {}
}
```

## `Arguments::decode_with_value_budget`

Decode a Run's or a Call's arguments, refusing a payload past a value budget.

```rust
impl Arguments {
    pub fn decode_with_value_budget(bytes: &[u8], budget: Option<usize>) -> Result<Self, Error> {}
}
```

## `MAX_NESTING_DEPTH`

The deepest a value may nest, shared by every walk over the Codec so the
peers refuse the same boundary.

```rust
pub const MAX_NESTING_DEPTH: usize;
```
