# MessagePack Codec

What a Codec author or an overlay builds on when it speaks the MessagePack
Codec. It covers the reader and the writer for the values the Codec carries.
Each endpoint builds its own objects from them.
Which values both peers carry is the payload peers' to hold.

## Includes

- `crates/kobako-codec/src/msgpack/codec.rs`
- `crates/kobako-codec/src/msgpack/codec/decoder.rs`
- `crates/kobako-codec/src/msgpack/codec/encoder.rs`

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

## `Encoder::from`

A writer that writes after the bytes it is given.

```rust
impl From<Vec<u8>> for Encoder {
    fn from(bytes: Vec<u8>) -> Self {}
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

## `Decoder::with_value_budget`

Refuse to read more values in all than a value budget allows, or read without one.

```rust
impl<'a> Decoder<'a> {
    pub fn with_value_budget(self, budget: Option<usize>) -> Self {}
}
```

## `Visitor`

What an overlay makes of each value the decoder reads, as its `Value`.
It builds its own objects straight from the bytes, and a type it does not
take is refused.

```rust
pub trait Visitor: Sized {}
```

## `Visitor::visit_unit`

Make the object for a nil.

```rust
pub trait Visitor {
    fn visit_unit(self) -> Result<Self::Value, Error>;
}
```

## `Visitor::visit_bool`

Make the object for a boolean.

```rust
pub trait Visitor {
    fn visit_bool(self, value: bool) -> Result<Self::Value, Error>;
}
```

## `Visitor::visit_i64`

Make the object for an integer that fits an `i64`.

```rust
pub trait Visitor {
    fn visit_i64(self, value: i64) -> Result<Self::Value, Error>;
}
```

## `Visitor::visit_u64`

Make the object for an integer above `i64::MAX`.

```rust
pub trait Visitor {
    fn visit_u64(self, value: u64) -> Result<Self::Value, Error>;
}
```

## `Visitor::visit_f64`

Make the object for a float.

```rust
pub trait Visitor {
    fn visit_f64(self, value: f64) -> Result<Self::Value, Error>;
}
```

## `Visitor::visit_str`

Make the object for a UTF-8 string.

```rust
pub trait Visitor {
    fn visit_str(self, text: &str) -> Result<Self::Value, Error>;
}
```

## `Visitor::visit_bytes`

Make the object for a byte string.

```rust
pub trait Visitor {
    fn visit_bytes(self, bytes: &[u8]) -> Result<Self::Value, Error>;
}
```

## `Visitor::visit_sym`

Make the object for a Symbol, by its name.

```rust
pub trait Visitor {
    fn visit_sym(self, name: &str) -> Result<Self::Value, Error>;
}
```

## `Visitor::visit_handle`

Make the object for a Capability Handle, by its id.

```rust
pub trait Visitor {
    fn visit_handle(self, id: u32) -> Result<Self::Value, Error>;
}
```

## `Visitor::visit_seq`

Make the object for an array, reading every element from the access.

```rust
pub trait Visitor {
    fn visit_seq<A: SeqAccess>(self, seq: A) -> Result<Self::Value, Error>;
}
```

## `Visitor::visit_map`

Make the object for a map, reading every entry from the access.

```rust
pub trait Visitor {
    fn visit_map<A: MapAccess>(self, map: A) -> Result<Self::Value, Error>;
}
```

## `SeqAccess`

The elements of an array, read one at a time.

```rust
pub trait SeqAccess {}
```

## `SeqAccess::next_element_seed`

Read the next element as a visitor makes it, or none past the last.

```rust
pub trait SeqAccess {
    fn next_element_seed<V: Visitor>(&mut self, visitor: V) -> Result<Option<V::Value>, Error>;
}
```

## `SeqAccess::size_hint`

The elements left, bounded by the bytes left to hold them.

```rust
pub trait SeqAccess {
    fn size_hint(&self) -> Option<usize>;
}
```

## `MapAccess`

The entries of a map, read one at a time, each key before its value.

```rust
pub trait MapAccess {}
```

## `MapAccess::next_key_seed`

Read the next key as a visitor makes it, or none past the last.

```rust
pub trait MapAccess {
    fn next_key_seed<K: Visitor>(&mut self, visitor: K) -> Result<Option<K::Value>, Error>;
}
```

## `MapAccess::next_value_seed`

Read the value of the key just read, as a visitor makes it.

```rust
pub trait MapAccess {
    fn next_value_seed<V: Visitor>(&mut self, visitor: V) -> Result<V::Value, Error>;
}
```

## `MapAccess::size_hint`

The entries left, bounded by the bytes left to hold them.

```rust
pub trait MapAccess {
    fn size_hint(&self) -> Option<usize>;
}
```

## `Decoder::read`

Read the next value, handing it to a visitor.

```rust
impl<'a> Decoder<'a> {
    pub fn read<V: Visitor>(&mut self, visitor: V) -> Result<V::Value, Error> {}
}
```

## `Decoder::end`

Refuse any bytes left after the payload value.

```rust
impl<'a> Decoder<'a> {
    pub fn end(&self) -> Result<(), Error> {}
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

## `Encoder::write_sint`

Append a signed integer in its shortest form.

```rust
impl Encoder {
    pub fn write_sint(&mut self, value: i64) -> Result<(), Error> {}
}
```

## `Encoder::write_uint`

Append an unsigned integer.

```rust
impl Encoder {
    pub fn write_uint(&mut self, value: u64) -> Result<(), Error> {}
}
```

## `Encoder::write_f64`

Append a float as a 64-bit float.

```rust
impl Encoder {
    pub fn write_f64(&mut self, value: f64) -> Result<(), Error> {}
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

## `MAX_NESTING_DEPTH`

The deepest a value may nest, shared by every walk over the Codec so the
peers refuse the same boundary.

```rust
pub const MAX_NESTING_DEPTH: usize;
```

## `cautious`

The elements to reserve for a hint, at most a mebibyte of them. A hint counts
what the sender declared, so an overlay reserves through this.

```rust
pub fn cautious<T>(hint: Option<usize>) -> usize {}
```
