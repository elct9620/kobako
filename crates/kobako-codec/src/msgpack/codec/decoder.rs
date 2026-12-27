//! Decoder: kobako-codec wire bytes handed value by value to a `Visitor`,
//! plus the `Decode` trait every wire value object implements.

use rmp::Marker;
use rmp::decode::{RmpRead, read_marker};

use super::{EXT_HANDLE, EXT_SYMBOL, Error, MAX_HANDLE_ID, MAX_NESTING_DEPTH};

/// What an overlay makes of each value the decoder reads, as serde's
/// `Visitor` is to a `Deserializer`. The decoder keeps framing, the nesting
/// bound, the value budget, and the UTF-8 and Handle checks, so a visitor
/// is handed only values already found valid and builds its own objects
/// from them. A value of a type the visitor does not take is refused.
pub trait Visitor: Sized {
    type Value;

    fn visit_unit(self) -> Result<Self::Value, Error> {
        Err(UNEXPECTED_TYPE_ERROR)
    }
    fn visit_bool(self, value: bool) -> Result<Self::Value, Error> {
        let _ = value;
        Err(UNEXPECTED_TYPE_ERROR)
    }
    fn visit_i64(self, value: i64) -> Result<Self::Value, Error> {
        let _ = value;
        Err(UNEXPECTED_TYPE_ERROR)
    }
    /// An integer above `i64::MAX`; every other integer is `visit_i64`'s.
    fn visit_u64(self, value: u64) -> Result<Self::Value, Error> {
        let _ = value;
        Err(UNEXPECTED_TYPE_ERROR)
    }
    fn visit_f64(self, value: f64) -> Result<Self::Value, Error> {
        let _ = value;
        Err(UNEXPECTED_TYPE_ERROR)
    }
    fn visit_str(self, text: &str) -> Result<Self::Value, Error> {
        let _ = text;
        Err(UNEXPECTED_TYPE_ERROR)
    }
    fn visit_bytes(self, bytes: &[u8]) -> Result<Self::Value, Error> {
        let _ = bytes;
        Err(UNEXPECTED_TYPE_ERROR)
    }
    /// A Symbol by its name: this schema's ext 0x00.
    fn visit_sym(self, name: &str) -> Result<Self::Value, Error> {
        let _ = name;
        Err(UNEXPECTED_TYPE_ERROR)
    }
    /// A Capability Handle by its id: this schema's ext 0x01.
    fn visit_handle(self, id: u32) -> Result<Self::Value, Error> {
        let _ = id;
        Err(UNEXPECTED_TYPE_ERROR)
    }
    /// An array, whose every element the visitor reads from `seq`.
    fn visit_seq<A: SeqAccess>(self, seq: A) -> Result<Self::Value, Error> {
        let _ = seq;
        Err(UNEXPECTED_TYPE_ERROR)
    }
    /// A map, whose every entry the visitor reads from `map`.
    fn visit_map<A: MapAccess>(self, map: A) -> Result<Self::Value, Error> {
        let _ = map;
        Err(UNEXPECTED_TYPE_ERROR)
    }
}

const UNEXPECTED_TYPE_ERROR: Error =
    Error::Malformed("a value of a type its position does not take");

/// The elements of an array, read one at a time.
pub trait SeqAccess {
    /// The next element as `visitor` makes it, or `None` past the last.
    fn next_element_seed<V: Visitor>(&mut self, visitor: V) -> Result<Option<V::Value>, Error>;

    /// The elements left, bounded by the bytes left to hold them.
    fn size_hint(&self) -> Option<usize>;
}

/// The entries of a map, read one at a time, each key before its value.
pub trait MapAccess {
    /// The next key as `visitor` makes it, or `None` past the last.
    fn next_key_seed<K: Visitor>(&mut self, visitor: K) -> Result<Option<K::Value>, Error>;

    /// The value of the key just read, as `visitor` makes it.
    fn next_value_seed<V: Visitor>(&mut self, visitor: V) -> Result<V::Value, Error>;

    /// The entries left, bounded by the bytes left to hold them.
    fn size_hint(&self) -> Option<usize>;
}

/// The most bytes one reservation takes ahead of the values that fill it,
/// as serde's `size_hint::cautious` takes.
const MAX_PREALLOC_BYTES: usize = 1024 * 1024;

/// The elements of `T` to reserve for `hint`, as serde's
/// `size_hint::cautious` answers. A hint counts what the sender declared,
/// and the bytes left bound it only by the smallest element, so a
/// collection reserving by the hint itself takes many times the payload at
/// each level it nests. Past this many, a collection grows as it fills.
pub fn cautious<T>(hint: Option<usize>) -> usize {
    match size_of::<T>() {
        0 => 0,
        size => hint.unwrap_or(0).min(MAX_PREALLOC_BYTES / size),
    }
}

impl<A: SeqAccess + ?Sized> SeqAccess for &mut A {
    fn next_element_seed<V: Visitor>(&mut self, visitor: V) -> Result<Option<V::Value>, Error> {
        (**self).next_element_seed(visitor)
    }
    fn size_hint(&self) -> Option<usize> {
        (**self).size_hint()
    }
}

impl<A: MapAccess + ?Sized> MapAccess for &mut A {
    fn next_key_seed<K: Visitor>(&mut self, visitor: K) -> Result<Option<K::Value>, Error> {
        (**self).next_key_seed(visitor)
    }
    fn next_value_seed<V: Visitor>(&mut self, visitor: V) -> Result<V::Value, Error> {
        (**self).next_value_seed(visitor)
    }
    fn size_hint(&self) -> Option<usize> {
        (**self).size_hint()
    }
}

#[derive(Debug)]
pub struct Decoder<'a> {
    input: &'a [u8],
    cursor: &'a [u8],
    budget: Option<usize>,
    /// How many values were read, whatever the budget charged for them.
    values_read: usize,
}

impl<'a> Decoder<'a> {
    pub fn new(input: &'a [u8]) -> Self {
        Self {
            input,
            cursor: input,
            budget: None,
            values_read: 0,
        }
    }

    /// Refuse to read more than `budget` values in all, each array, map,
    /// key, and element counting as one, and what a map key holds once more,
    /// each 64 of its bytes counting as a value, as a host hashes it. A key
    /// holding a NaN counts whole once more for
    /// each such key the map already holds. `None` reads without a budget.
    pub fn with_value_budget(mut self, budget: Option<usize>) -> Self {
        self.budget = budget;
        self
    }

    pub fn position(&self) -> usize {
        self.input.len() - self.cursor.len()
    }

    pub fn is_at_end(&self) -> bool {
        self.cursor.is_empty()
    }

    /// Read the next value, handing it to `visitor`.
    pub fn read<V: Visitor>(&mut self, visitor: V) -> Result<V::Value, Error> {
        self.read_any(visitor, 0).map(|(value, _)| value)
    }

    /// Refuse any bytes left. Every payload is exactly one msgpack value, so
    /// bytes left over after it signal a host↔guest framing desync. The host
    /// codec rejects the same case ("extra bytes after the deserialized
    /// object"); matching that here keeps the two wire peers equally strict
    /// and fails loud instead of silently decoding a truncated stream.
    pub fn end(&self) -> Result<(), Error> {
        if !self.is_at_end() {
            return Err(Error::Malformed("trailing bytes after the payload value"));
        }
        Ok(())
    }

    /// Read one value and whether it is a NaN or holds one anywhere inside.
    ///
    /// Recursing past `MAX_NESTING_DEPTH` is refused as a clean error, so a
    /// deeply nested payload cannot overflow the wasm stack. Each value read
    /// spends one of the budget, so a payload cannot build more than it allows.
    fn read_any<V: Visitor>(
        &mut self,
        visitor: V,
        depth: usize,
    ) -> Result<(V::Value, bool), Error> {
        if depth > MAX_NESTING_DEPTH {
            return Err(Error::Malformed("nesting exceeds maximum depth"));
        }
        spend(&mut self.budget, 1)?;
        self.values_read += 1;
        let marker = read_marker(&mut self.cursor).map_err(|_| Error::Truncated)?;
        let value = match marker {
            Marker::Null => visitor.visit_unit()?,
            Marker::True => visitor.visit_bool(true)?,
            Marker::False => visitor.visit_bool(false)?,

            Marker::FixPos(n) => visitor.visit_i64(i64::from(n))?,
            Marker::FixNeg(n) => visitor.visit_i64(i64::from(n))?,
            Marker::U8 => visitor.visit_i64(i64::from(self.cursor.read_data_u8()?))?,
            Marker::U16 => visitor.visit_i64(i64::from(self.cursor.read_data_u16()?))?,
            Marker::U32 => visitor.visit_i64(i64::from(self.cursor.read_data_u32()?))?,
            Marker::U64 => {
                let n = self.cursor.read_data_u64()?;
                match i64::try_from(n) {
                    Ok(n) => visitor.visit_i64(n)?,
                    Err(_) => visitor.visit_u64(n)?,
                }
            }
            Marker::I8 => visitor.visit_i64(i64::from(self.cursor.read_data_i8()?))?,
            Marker::I16 => visitor.visit_i64(i64::from(self.cursor.read_data_i16()?))?,
            Marker::I32 => visitor.visit_i64(i64::from(self.cursor.read_data_i32()?))?,
            Marker::I64 => visitor.visit_i64(self.cursor.read_data_i64()?)?,

            Marker::F32 => {
                let f = f64::from(self.cursor.read_data_f32()?);
                return Ok((visitor.visit_f64(f)?, f.is_nan()));
            }
            Marker::F64 => {
                let f = self.cursor.read_data_f64()?;
                return Ok((visitor.visit_f64(f)?, f.is_nan()));
            }

            Marker::FixStr(len) => self.read_str_body(visitor, len as usize)?,
            Marker::Str8 => {
                let len = self.cursor.read_data_u8()? as usize;
                self.read_str_body(visitor, len)?
            }
            Marker::Str16 => {
                let len = self.cursor.read_data_u16()? as usize;
                self.read_str_body(visitor, len)?
            }
            Marker::Str32 => {
                let len = self.cursor.read_data_u32()? as usize;
                self.read_str_body(visitor, len)?
            }

            Marker::Bin8 => {
                let len = self.cursor.read_data_u8()? as usize;
                visitor.visit_bytes(self.take(len)?)?
            }
            Marker::Bin16 => {
                let len = self.cursor.read_data_u16()? as usize;
                visitor.visit_bytes(self.take(len)?)?
            }
            Marker::Bin32 => {
                let len = self.cursor.read_data_u32()? as usize;
                visitor.visit_bytes(self.take(len)?)?
            }

            Marker::FixArray(len) => return self.read_seq(visitor, len as usize, depth),
            Marker::Array16 => {
                let len = self.cursor.read_data_u16()? as usize;
                return self.read_seq(visitor, len, depth);
            }
            Marker::Array32 => {
                let len = self.cursor.read_data_u32()? as usize;
                return self.read_seq(visitor, len, depth);
            }

            Marker::FixMap(len) => return self.read_map(visitor, len as usize, depth),
            Marker::Map16 => {
                let len = self.cursor.read_data_u16()? as usize;
                return self.read_map(visitor, len, depth);
            }
            Marker::Map32 => {
                let len = self.cursor.read_data_u32()? as usize;
                return self.read_map(visitor, len, depth);
            }

            Marker::FixExt1 => self.read_ext(visitor, 1)?,
            Marker::FixExt2 => self.read_ext(visitor, 2)?,
            Marker::FixExt4 => self.read_ext(visitor, 4)?,
            Marker::FixExt8 => self.read_ext(visitor, 8)?,
            Marker::FixExt16 => self.read_ext(visitor, 16)?,
            Marker::Ext8 => {
                let len = self.cursor.read_data_u8()? as usize;
                self.read_ext(visitor, len)?
            }
            Marker::Ext16 => {
                let len = self.cursor.read_data_u16()? as usize;
                self.read_ext(visitor, len)?
            }
            Marker::Ext32 => {
                let len = self.cursor.read_data_u32()? as usize;
                self.read_ext(visitor, len)?
            }

            Marker::Reserved => return Err(Error::InvalidType),
        };
        Ok((value, false))
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        if self.cursor.len() < n {
            return Err(Error::Truncated);
        }
        let (head, tail) = self.cursor.split_at(n);
        self.cursor = tail;
        Ok(head)
    }

    fn read_str_body<V: Visitor>(&mut self, visitor: V, len: usize) -> Result<V::Value, Error> {
        let text = core::str::from_utf8(self.take(len)?).map_err(|_| Error::Utf8)?;
        visitor.visit_str(text)
    }

    fn read_seq<V: Visitor>(
        &mut self,
        visitor: V,
        len: usize,
        depth: usize,
    ) -> Result<(V::Value, bool), Error> {
        let mut elements = Elements {
            decoder: self,
            left: len,
            depth,
            holds_nan: false,
        };
        let value = visitor.visit_seq(&mut elements)?;
        if elements.left > 0 {
            return Err(Error::Malformed("an array's visitor left elements unread"));
        }
        Ok((value, elements.holds_nan))
    }

    fn read_map<V: Visitor>(
        &mut self,
        visitor: V,
        len: usize,
        depth: usize,
    ) -> Result<(V::Value, bool), Error> {
        let mut entries = Entries {
            decoder: self,
            left: len,
            depth,
            holds_nan: false,
            nan_keys: 0,
            value_due: false,
        };
        let value = visitor.visit_map(&mut entries)?;
        if entries.left > 0 || entries.value_due {
            return Err(Error::Malformed("a map's visitor left entries unread"));
        }
        Ok((value, entries.holds_nan))
    }

    fn read_ext<V: Visitor>(&mut self, visitor: V, len: usize) -> Result<V::Value, Error> {
        let ty = self.cursor.read_data_i8()?;
        match ty {
            EXT_SYMBOL => {
                let name = core::str::from_utf8(self.take(len)?).map_err(|_| Error::Utf8)?;
                visitor.visit_sym(name)
            }
            EXT_HANDLE => {
                if len != 4 {
                    return Err(Error::InvalidHandle);
                }
                let id = self.cursor.read_data_u32()?;
                if id == 0 || id > MAX_HANDLE_ID {
                    return Err(Error::InvalidHandle);
                }
                visitor.visit_handle(id)
            }
            _ => Err(Error::InvalidType),
        }
    }
}

/// An array's elements as the decoder hands them out.
struct Elements<'d, 'a> {
    decoder: &'d mut Decoder<'a>,
    left: usize,
    depth: usize,
    holds_nan: bool,
}

impl SeqAccess for Elements<'_, '_> {
    fn next_element_seed<V: Visitor>(&mut self, visitor: V) -> Result<Option<V::Value>, Error> {
        if self.left == 0 {
            return Ok(None);
        }
        self.left -= 1;
        let (value, nan) = self.decoder.read_any(visitor, self.depth + 1)?;
        self.holds_nan |= nan;
        Ok(Some(value))
    }

    // Every msgpack value is at least one byte, so the element count cannot
    // exceed the bytes left; bounding the hint there keeps a forged `array 32`
    // length from reserving a huge buffer before the read reaches `Truncated`.
    fn size_hint(&self) -> Option<usize> {
        Some(self.left.min(self.decoder.cursor.len()))
    }
}

/// A map's entries as the decoder hands them out.
struct Entries<'d, 'a> {
    decoder: &'d mut Decoder<'a>,
    left: usize,
    depth: usize,
    holds_nan: bool,
    nan_keys: usize,
    /// A key has been read and its value has not.
    value_due: bool,
}

impl MapAccess for Entries<'_, '_> {
    fn next_key_seed<K: Visitor>(&mut self, visitor: K) -> Result<Option<K::Value>, Error> {
        if self.value_due {
            return Err(Error::Malformed(
                "a map's visitor read a key before a value",
            ));
        }
        if self.left == 0 {
            return Ok(None);
        }
        self.left -= 1;
        let (read_before, starts_at) = (self.decoder.values_read, self.decoder.position());
        let (key, nan) = self.decoder.read_any(visitor, self.depth + 1)?;
        let key_values = self.decoder.values_read - read_before;
        // A key holding no other is hashed once, as its bytes were read once.
        let key_bytes = match key_values {
            1 => 0,
            _ => self.decoder.position() - starts_at,
        };
        let key_cost = key_values + key_bytes / KEY_BYTES_PER_VALUE;
        // A host keeping the map in a hash table hashes each value a key
        // holds, at every map that key is nested through.
        spend(&mut self.decoder.budget, key_cost - 1)?;
        // It compares each NaN-holding key with every one before it, as all
        // NaNs hash alike and none equals another, and one comparison may walk
        // the whole key.
        if nan {
            let compared = key_cost.saturating_mul(self.nan_keys);
            spend(&mut self.decoder.budget, compared)?;
            self.nan_keys += 1;
        }
        self.holds_nan |= nan;
        self.value_due = true;
        Ok(Some(key))
    }

    fn next_value_seed<V: Visitor>(&mut self, visitor: V) -> Result<V::Value, Error> {
        if !self.value_due {
            return Err(Error::Malformed("a map's visitor read a value with no key"));
        }
        self.value_due = false;
        let (value, nan) = self.decoder.read_any(visitor, self.depth + 1)?;
        self.holds_nan |= nan;
        Ok(value)
    }

    // A pair is at least two bytes, a key byte and a value byte, so half the
    // bytes left bound the entry count, as `Elements` bounds its elements.
    fn size_hint(&self) -> Option<usize> {
        Some(self.left.min(self.decoder.cursor.len() / 2))
    }
}

/// How many bytes of a key that holds others cost as much as one value, so
/// hashing them again spends `MAX_PAYLOAD_VALUES` over 16 MiB, the bytes of
/// one message at its largest.
const KEY_BYTES_PER_VALUE: usize = 64;

/// Take `values` from `budget`, or refuse once it has fewer left.
fn spend(budget: &mut Option<usize>, values: usize) -> Result<(), Error> {
    if let Some(left) = budget {
        *left = left.checked_sub(values).ok_or(Error::Malformed(
            "payload holds more values than its budget",
        ))?;
    }
    Ok(())
}

/// The decode half of `Encode`: read a payload document from a `Decoder`,
/// as serde's `Deserialize` does from a `Deserializer`. Returns
/// `Error::Malformed` when the bytes parse as a value but do not match the
/// document's expected shape. The two halves are separate traits so an
/// implementation carries only the direction its side needs; a document
/// read and written on the same side carries both. Like `Encode`, it is
/// open to a schema's own documents.
pub trait Decode: Sized {
    fn decode(decoder: &mut Decoder<'_>) -> Result<Self, Error>;
}

/// The one `T` that `bytes` hold, refusing any bytes after it, as
/// serde_json's `from_slice` reads. A caller bounding the read with a value
/// budget reads through its own `Decoder` and calls `Decoder::end`.
pub fn from_slice<T: Decode>(bytes: &[u8]) -> Result<T, Error> {
    let mut decoder = Decoder::new(bytes);
    let value = T::decode(&mut decoder)?;
    decoder.end()?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    // The round-trip cases exercise the decoder's reconstruction of what
    // the encoder wrote, so the test value tree rides in as a fixture.
    use crate::msgpack::codec::value::{self, ReadValue, Value};

    fn roundtrip(v: &Value) -> Value {
        let bytes = encode(v);
        let mut dec = Decoder::new(&bytes);
        let out = dec.read_value().expect("decode");
        assert!(dec.is_at_end(), "decoder must consume all bytes");
        out
    }

    fn encode(v: &Value) -> Vec<u8> {
        value::encode(v).expect("encode")
    }

    // @behavior WP-074
    #[test]
    fn decoder_tracks_position() {
        let bytes = [0xc0_u8];
        let dec = Decoder::new(&bytes);
        assert_eq!(dec.position(), 0);
        assert!(!dec.is_at_end());
    }

    // @behavior WP-075
    #[test]
    fn decoder_empty_input_is_at_end() {
        let dec = Decoder::new(&[]);
        assert!(dec.is_at_end());
    }

    // @behavior WP-077
    #[test]
    fn read_sole_value_accepts_a_sole_value() {
        let bytes = encode(&Value::Int(42));
        let mut dec = Decoder::new(&bytes);
        assert_eq!(dec.read_sole_value(), Ok(Value::Int(42)));
    }

    // @behavior WP-057
    #[test]
    fn read_sole_value_rejects_trailing_bytes() {
        // Two concatenated values: an envelope buffer must hold exactly
        // one, so the second is a framing desync the host codec rejects too.
        let mut bytes = encode(&Value::Int(1));
        bytes.extend(encode(&Value::Int(2)));
        let mut dec = Decoder::new(&bytes);
        assert_eq!(
            dec.read_sole_value(),
            Err(Error::Malformed("trailing bytes after the payload value"))
        );
    }

    // @behavior WP-037
    #[test]
    fn decoder_accepts_nesting_at_max_depth() {
        // A value nested exactly to the cap round-trips — the boundary
        // value is accepted, mirroring the encode-side limit.
        let mut v = Value::Nil;
        for _ in 0..MAX_NESTING_DEPTH {
            v = Value::Array(vec![v]);
        }
        assert_eq!(roundtrip(&v), v);
    }

    // @behavior WP-034
    #[test]
    fn decoder_rejects_nesting_past_max_depth() {
        // One level past the cap fails as a clean wire error instead of
        // recursing until the wasm stack overflows and hard-traps the
        // guest. `0x91` is a one-element fixarray, `0xc0` the innermost nil.
        let mut bytes = vec![0x91u8; MAX_NESTING_DEPTH + 1];
        bytes.push(0xc0);
        let mut dec = Decoder::new(&bytes);
        assert_eq!(
            dec.read_value(),
            Err(Error::Malformed("nesting exceeds maximum depth"))
        );
    }

    // @behavior WP-078
    #[test]
    fn decoder_rejects_forged_array_length_without_eager_alloc() {
        // An `array 32` header claiming u32::MAX elements with no body
        // must fail as a clean Truncated error — not pre-allocate a
        // multi-gigabyte Vec and abort before the read loop runs. The
        // element count cannot exceed the remaining bytes.
        let bytes = [0xdd, 0xff, 0xff, 0xff, 0xff];
        let mut dec = Decoder::new(&bytes);
        assert_eq!(dec.read_value(), Err(Error::Truncated));
    }

    // @behavior WP-079
    #[test]
    fn decoder_rejects_forged_map_length_without_eager_alloc() {
        // A `map 32` header claiming u32::MAX pairs must fail as a clean
        // Truncated error rather than pre-allocate against the forged length.
        // A short real body (one `1 => 2` pair) exercises the reservation
        // against a non-zero remaining-bytes bound before the loop runs dry.
        let bytes = [0xdf, 0xff, 0xff, 0xff, 0xff, 0x01, 0x02];
        let mut dec = Decoder::new(&bytes);
        assert_eq!(dec.read_value(), Err(Error::Truncated));
    }

    // @behavior WP-102
    #[test]
    fn a_reservation_by_a_hint_stops_at_a_mebibyte() {
        assert_eq!(
            (
                cautious::<[u8; 32]>(Some(usize::MAX)),
                cautious::<[u8; 32]>(Some(3)),
                cautious::<[u8; 32]>(None),
                cautious::<()>(Some(usize::MAX)),
            ),
            (32_768, 3, 0, 0),
            "cautious must answer a hint past a mebibyte of 32-byte elements with 32768, a hint \
             of 3 with 3, and no hint or an element without a size with 0"
        );
    }

    // @behavior WP-009 WP-010 WP-011
    #[test]
    fn nil_and_both_bools_survive_a_round_trip() {
        assert_eq!(roundtrip(&Value::Nil), Value::Nil);
        assert_eq!(roundtrip(&Value::Bool(true)), Value::Bool(true));
        assert_eq!(roundtrip(&Value::Bool(false)), Value::Bool(false));
    }

    // @behavior WP-012 WP-013 WP-014
    #[test]
    fn an_int_at_each_frame_boundary_survives_a_round_trip() {
        let cases: &[i64] = &[
            0,
            1,
            -1,
            127,
            128,
            -32,
            -33,
            i64::from(i8::MIN),
            i64::from(i8::MIN) - 1,
            i64::from(i16::MAX),
            i64::from(i16::MIN),
            i64::from(i16::MIN) - 1,
            i64::from(i32::MAX),
            i64::from(i32::MIN),
            i64::from(i32::MIN) - 1,
            i64::MAX,
            i64::MIN,
            255,
            256,
            65_535,
            65_536,
            0xffff_ffff,
            0x1_0000_0000,
        ];
        for &n in cases {
            assert_eq!(roundtrip(&Value::Int(n)), Value::Int(n), "Int({})", n);
        }
    }

    // @behavior WP-080 WP-081
    #[test]
    fn a_round_trip_keeps_a_uint_only_above_the_i64_range() {
        assert_eq!(roundtrip(&Value::UInt(u64::MAX)), Value::UInt(u64::MAX));
        assert_eq!(
            roundtrip(&Value::UInt(i64::MAX as u64)),
            Value::Int(i64::MAX)
        );
    }

    // @behavior WP-016
    #[test]
    fn zero_and_the_infinities_survive_a_round_trip() {
        match roundtrip(&Value::Float(0.0)) {
            Value::Float(f) => {
                assert_eq!(f, 0.0);
                assert!(f.is_sign_positive());
            }
            other => panic!("unexpected: {:?}", other),
        }
        match roundtrip(&Value::Float(-0.0)) {
            Value::Float(f) => assert_eq!(f, 0.0),
            other => panic!("unexpected: {:?}", other),
        }
        match roundtrip(&Value::Float(f64::INFINITY)) {
            Value::Float(f) => assert!(f.is_infinite() && f.is_sign_positive()),
            other => panic!("unexpected: {:?}", other),
        }
        match roundtrip(&Value::Float(f64::NEG_INFINITY)) {
            Value::Float(f) => assert!(f.is_infinite() && f.is_sign_negative()),
            other => panic!("unexpected: {:?}", other),
        }
        assert_eq!(
            roundtrip(&Value::Float(std::f64::consts::PI)),
            Value::Float(std::f64::consts::PI)
        );
    }

    // @behavior WP-017
    #[test]
    fn nan_survives_a_round_trip() {
        match roundtrip(&Value::Float(f64::NAN)) {
            Value::Float(f) => assert!(f.is_nan()),
            other => panic!("unexpected: {:?}", other),
        }
    }

    // @behavior WP-099
    #[test]
    fn negative_zero_keeps_its_sign_through_a_round_trip() {
        match roundtrip(&Value::Float(-0.0)) {
            Value::Float(f) => assert!(f.is_sign_negative()),
            other => panic!("unexpected: {:?}", other),
        }
    }

    // @behavior WP-018 WP-019 WP-020 WP-021 WP-022
    #[test]
    fn a_string_of_each_frame_length_or_multibyte_survives_a_round_trip() {
        let cases = vec![
            String::new(),
            "a".to_string(),
            "a".repeat(31),
            "a".repeat(32),
            "a".repeat(255),
            "a".repeat(256),
            "a".repeat(65_535),
            "a".repeat(65_536),
            "蒼時弦也".to_string(),
            "🌸 cherry blossom".to_string(),
        ];
        for s in cases {
            assert_eq!(roundtrip(&Value::Str(s.clone())), Value::Str(s));
        }
    }

    // @behavior WP-023
    #[test]
    fn a_binary_of_non_utf8_bytes_survives_a_round_trip() {
        let cases = vec![
            Vec::<u8>::new(),
            vec![0x00, 0xff, 0xfe, 0x80, 0xc0],
            vec![0xff; 255],
            vec![0xab; 256],
            vec![0xcd; 65_536],
        ];
        for b in cases {
            assert_eq!(roundtrip(&Value::Bin(b.clone())), Value::Bin(b));
        }
    }

    // @behavior WP-025 WP-027
    #[test]
    fn an_empty_or_nested_array_survives_a_round_trip() {
        assert_eq!(roundtrip(&Value::Array(vec![])), Value::Array(vec![]));
        let nested = Value::Array(vec![
            Value::Int(1),
            Value::Array(vec![Value::Bool(true), Value::Nil]),
            Value::Str("x".into()),
        ]);
        assert_eq!(roundtrip(&nested), nested);
        let big = Value::Array((0..16).map(Value::Int).collect());
        assert_eq!(roundtrip(&big), big);
    }

    // @behavior WP-029 WP-030 WP-032
    #[test]
    fn an_empty_or_nested_map_survives_a_round_trip() {
        assert_eq!(roundtrip(&Value::Map(vec![])), Value::Map(vec![]));
        let m = Value::Map(vec![
            (Value::Str("a".into()), Value::Int(1)),
            (
                Value::Str("nested".into()),
                Value::Map(vec![(Value::Str("k".into()), Value::Bool(false))]),
            ),
        ]);
        assert_eq!(roundtrip(&m), m);
        // 16 entries cross the fixmap ceiling into a map 16 frame, so the
        // decoder's wider length arm runs (mirrors the array 16 case above).
        let big = Value::Map((0..16).map(|i| (Value::Int(i), Value::Nil)).collect());
        assert_eq!(roundtrip(&big), big);
    }

    // @behavior WP-038
    #[test]
    fn a_symbol_of_each_frame_width_survives_a_round_trip() {
        // Empty Symbol (`:""`) is wire-legal — exercised explicitly so a
        // future encoder regression that emits no-payload framing fails.
        // The sweep spans every ext frame width so each decode arm runs:
        // 16 bytes rides a fixext16 frame, 65536 an ext 32 frame.
        for name in [
            String::new(),
            "a".to_string(),
            "ab".to_string(),
            "abc".to_string(),
            "abcdefgh".to_string(),
            "a".repeat(16),
            "a".repeat(255),
            "a".repeat(256),
            "a".repeat(65_536),
            "蒼時弦也".to_string(),
        ] {
            assert_eq!(roundtrip(&Value::Sym(name.clone())), Value::Sym(name));
        }
    }

    // @behavior WP-041 WP-042
    #[test]
    fn the_lowest_and_highest_handles_survive_a_round_trip() {
        // Handle id 0 is a wire-violation at the codec layer (caller built
        // an invalid Value); narrow round-trip to legal ids only.
        assert_eq!(roundtrip(&Value::Handle(1)), Value::Handle(1));
        assert_eq!(
            roundtrip(&Value::Handle(MAX_HANDLE_ID)),
            Value::Handle(MAX_HANDLE_ID)
        );
    }

    // @behavior WP-033
    #[test]
    fn a_deeply_nested_mixed_value_survives_a_round_trip() {
        let v = Value::Array(vec![
            Value::Handle(7),
            Value::Map(vec![
                (
                    Value::Str("xs".into()),
                    Value::Array(vec![Value::Int(1), Value::Int(-1), Value::Float(2.5)]),
                ),
                (Value::Str("err".into()), Value::Sym("boom".into())),
                (Value::Str("blob".into()), Value::Bin(vec![0, 1, 2, 3])),
            ]),
        ]);
        assert_eq!(roundtrip(&v), v);
    }

    // @behavior WP-040
    #[test]
    fn decode_sym_with_invalid_utf8_returns_utf8_error() {
        // `c7 02 00 ff fe` — ext 8, len=2, type=0x00, non-UTF-8 bytes.
        let bytes = [0xc7, 0x02, 0x00, 0xff, 0xfe];
        let mut dec = Decoder::new(&bytes);
        assert_eq!(dec.read_value(), Err(Error::Utf8));
    }

    // @behavior WP-048 WP-049 WP-097
    #[test]
    fn decode_truncated_input_returns_truncated() {
        let bytes = [0xa3];
        let mut dec = Decoder::new(&bytes);
        assert_eq!(dec.read_value(), Err(Error::Truncated));

        let bytes = [0xcd, 0x00];
        let mut dec = Decoder::new(&bytes);
        assert_eq!(dec.read_value(), Err(Error::Truncated));

        let mut dec = Decoder::new(&[]);
        assert_eq!(dec.read_value(), Err(Error::Truncated));

        // fixext 1 marker with its type byte truncated — read_ext meets an
        // empty cursor where the ext type must be.
        let mut dec = Decoder::new(&[0xd4]);
        assert_eq!(dec.read_value(), Err(Error::Truncated));
    }

    // @behavior WP-051 WP-052
    #[test]
    fn decode_invalid_type_tag_returns_invalid_type() {
        // 0xc1 is reserved/never used in msgpack.
        let bytes = [0xc1];
        let mut dec = Decoder::new(&bytes);
        assert_eq!(dec.read_value(), Err(Error::InvalidType));

        // fixext 1 with an unknown ext code (0x05 — not 0x01 or 0x02).
        let bytes = [0xd4, 0x05, 0x00];
        let mut dec = Decoder::new(&bytes);
        assert_eq!(dec.read_value(), Err(Error::InvalidType));
    }

    // @behavior WP-053
    #[test]
    fn decode_invalid_utf8_in_str_returns_utf8() {
        let bytes = [0xa2, 0xff, 0xfe];
        let mut dec = Decoder::new(&bytes);
        assert_eq!(dec.read_value(), Err(Error::Utf8));
    }

    // @behavior WP-047
    #[test]
    fn decode_handle_with_wrong_payload_length_returns_invalid_handle() {
        // fixext 1 with type 0x01 — Handle with only 1 payload byte.
        let bytes = [0xd4, 0x01, 0x00];
        let mut dec = Decoder::new(&bytes);
        assert_eq!(dec.read_value(), Err(Error::InvalidHandle));
    }

    // @behavior WP-046
    #[test]
    fn decode_handle_above_cap_returns_invalid_handle() {
        let bytes = [0xd6, 0x01, 0x80, 0x00, 0x00, 0x00];
        let mut dec = Decoder::new(&bytes);
        assert_eq!(dec.read_value(), Err(Error::InvalidHandle));
    }

    // @behavior WP-045
    #[test]
    fn decode_handle_zero_returns_invalid_handle() {
        // ID 0 is the reserved invalid sentinel; forged bytes carrying
        // it must be a wire violation,
        // matching the Ruby peer's Handle::MIN_ID floor.
        let bytes = [0xd6, 0x01, 0x00, 0x00, 0x00, 0x00];
        let mut dec = Decoder::new(&bytes);
        assert_eq!(dec.read_value(), Err(Error::InvalidHandle));
    }

    // @behavior WP-080
    #[test]
    fn decode_uint64_above_i64max_uses_uint_variant() {
        let mut bytes = vec![0xcf];
        bytes.extend_from_slice(&u64::MAX.to_be_bytes());
        let mut dec = Decoder::new(&bytes);
        assert_eq!(dec.read_value(), Ok(Value::UInt(u64::MAX)));
    }

    // @behavior WP-082
    #[test]
    fn decode_accepts_float32_payload() {
        let mut bytes = vec![0xca];
        bytes.extend_from_slice(&1.5f32.to_be_bytes());
        let mut dec = Decoder::new(&bytes);
        match dec.read_value() {
            Ok(Value::Float(f)) => assert_eq!(f, 1.5),
            other => panic!("unexpected: {:?}", other),
        }
    }

    /// Whether decoding `bytes` within `budget` values is refused.
    fn refused_within(bytes: &[u8], budget: usize) -> bool {
        Decoder::new(bytes)
            .with_value_budget(Some(budget))
            .read_value()
            .is_err()
    }

    const NAN64: [u8; 9] = [0xcb, 0x7f, 0xf8, 0, 0, 0, 0, 0, 0];
    const NAN32: [u8; 5] = [0xca, 0x7f, 0xc0, 0, 0];

    #[test]
    fn each_nan_key_costs_one_value_for_each_nan_key_before_it() {
        // {NaN => 0, NaN => 0, NaN => 0}: seven values, and the keys after
        // the first cost 1 and 2 more.
        let map = [&[0x83][..], &NAN64, &[0], &NAN32, &[0], &NAN64, &[0]].concat();
        assert_eq!(
            (refused_within(&map, 10), refused_within(&map, 9)),
            (false, true),
            "a map's third NaN key must cost the two NaN keys before it as well as itself"
        );
    }

    #[test]
    fn a_key_holding_a_nan_inside_costs_as_a_nan_key() {
        // {[NaN] => 0, [1, NaN] => 0}: eight values, three more for hashing
        // what the keys hold, and three for comparing the second key whole.
        let map = [&[0x82, 0x91][..], &NAN64, &[0, 0x92, 0x01], &NAN64, &[0]].concat();
        assert_eq!(
            (refused_within(&map, 14), refused_within(&map, 13)),
            (false, true),
            "a key holding a NaN inside an array must cost all it holds for the NaN key before it"
        );
    }

    #[test]
    fn a_key_costs_what_it_holds_again_at_each_map_it_is_nested_through() {
        // {[1, 2] => 0}: five values and the two the key holds.
        let once = [0x81, 0x92, 0x01, 0x02, 0x00];
        // {{[1, 2] => 0} => 0}: seven values, the two the inner key holds,
        // and the four the outer one does.
        let twice = [0x81, 0x81, 0x92, 0x01, 0x02, 0x00, 0x00];
        assert_eq!(
            (
                [7, 6].map(|budget| refused_within(&once, budget)),
                [13, 12].map(|budget| refused_within(&twice, budget)),
            ),
            ([false, true], [false, true]),
            "a map key must cost the values it holds once more for each map it is a key of, \
             directly or inside another key"
        );
    }

    #[test]
    fn a_key_costs_its_bytes_at_each_map_it_is_nested_through() {
        // [a str of 125 bytes], 128 bytes in all, so two values more.
        let inner = [&[0x91, 0xd9, 125][..], &[b'x'; 125]].concat();
        // {inner => 0}: four values, and the one and the two the key costs.
        let once = [&[0x81][..], &inner, &[0]].concat();
        // {{inner => 0} => 0}: six values, three for the inner key, and for
        // the outer one the three it holds and the two its 130 bytes cost.
        let twice = [&[0x81][..], &once, &[0]].concat();
        assert_eq!(
            (
                [7, 6].map(|budget| refused_within(&once, budget)),
                [14, 13].map(|budget| refused_within(&twice, budget)),
            ),
            ([false, true], [false, true]),
            "a map key holding others must cost one value for each 64 of its bytes at each map \
             it is a key of"
        );
    }

    #[test]
    fn a_str_key_costs_one_value() {
        // {"ab" => [1, 2]}: five values.
        let map = [0x81, 0xa2, b'a', b'b', 0x92, 0x01, 0x02];
        assert_eq!(
            [5, 4].map(|budget| refused_within(&map, budget)),
            [false, true],
            "a key holding no other value, and what a map's value holds, must cost no more than \
             one value each"
        );
    }

    #[test]
    fn a_nan_as_a_value_or_in_another_map_costs_nothing_more() {
        // [{NaN => NaN}, {NaN => 0}]: seven values, each map holding one NaN key.
        let payload = [&[0x92, 0x81][..], &NAN64, &NAN64, &[0x81], &NAN64, &[0]].concat();
        assert_eq!(
            (refused_within(&payload, 7), refused_within(&payload, 6)),
            (false, true),
            "a NaN value, or a NaN key in another map, must cost no more than one value"
        );
    }

    /// Reads an array's first element and stops.
    struct ReadsFirstElement;

    impl Visitor for ReadsFirstElement {
        type Value = ();

        fn visit_i64(self, _: i64) -> Result<(), Error> {
            Ok(())
        }
        fn visit_seq<A: SeqAccess>(self, mut seq: A) -> Result<(), Error> {
            seq.next_element_seed(ReadsFirstElement).map(|_| ())
        }
    }

    #[test]
    fn a_visitor_leaving_elements_unread_is_refused() {
        // [1, 2]: the visitor reads only the 1.
        let mut decoder = Decoder::new(&[0x92, 0x01, 0x02]);
        assert!(
            matches!(decoder.read(ReadsFirstElement), Err(Error::Malformed(_))),
            "an array whose visitor stops before its last element must be refused, \
             or the next read would start inside it"
        );
    }

    #[test]
    fn a_type_the_visitor_does_not_take_is_refused() {
        // "a", a str the visitor has no `visit_str` for.
        let mut decoder = Decoder::new(&[0xa1, b'a']);
        assert!(
            matches!(decoder.read(ReadsFirstElement), Err(Error::Malformed(_))),
            "a value of a type the visitor does not take must be refused, not dropped"
        );
    }

    #[test]
    fn end_refuses_bytes_left_after_the_value() {
        let mut decoder = Decoder::new(&[0x01, 0x02]);
        decoder
            .read(ReadsFirstElement)
            .expect("the first value reads");
        assert!(
            matches!(decoder.end(), Err(Error::Malformed(_))),
            "bytes left after the payload value must be refused"
        );
    }

    /// Reads a map's first key and stops before its value.
    struct ReadsFirstKey;

    impl Visitor for ReadsFirstKey {
        type Value = ();

        fn visit_i64(self, _: i64) -> Result<(), Error> {
            Ok(())
        }
        fn visit_map<A: MapAccess>(self, mut map: A) -> Result<(), Error> {
            map.next_key_seed(ReadsFirstKey).map(|_| ())
        }
    }

    #[test]
    fn a_visitor_leaving_a_value_unread_is_refused() {
        // {1 => 2}: the visitor reads the key and not its value.
        let mut decoder = Decoder::new(&[0x81, 0x01, 0x02]);
        assert!(
            matches!(decoder.read(ReadsFirstKey), Err(Error::Malformed(_))),
            "a map whose visitor stops after a key must be refused, \
             or the next read would start at that key's value"
        );
    }
}
