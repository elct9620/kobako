//! Encoder: a `Value` tree to its kobako-codec wire bytes, plus the
//! `Encode` trait every wire value object implements.

use rmp::encode::{
    write_array_len, write_bin, write_bool, write_ext_meta, write_f64, write_map_len, write_nil,
    write_sint, write_str, write_uint,
};

use super::{Error, Value, EXT_HANDLE, EXT_SYMBOL, MAX_HANDLE_ID, MAX_NESTING_DEPTH};

#[derive(Debug, Default)]
pub struct Encoder {
    buf: Vec<u8>,
}

impl Encoder {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    /// Encode one `Value` to its wire bytes — the single-value entry the
    /// transport envelopes share, peer of the Ruby codec's `Encoder.encode`.
    pub fn encode(value: &Value) -> Result<Vec<u8>, Error> {
        let mut enc = Encoder::new();
        enc.write_value(value)?;
        Ok(enc.into_bytes())
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub fn write_value(&mut self, value: &Value) -> Result<(), Error> {
        self.write_value_at(value, 0)
    }

    /// Encode one `Value` at nesting level `depth`. Recursing past
    /// `MAX_NESTING_DEPTH` is refused as a clean error, mirroring the
    /// decoder's `read_value_from` guard so an over-deep `Value` tree cannot
    /// overflow the wasm stack on the way out either.
    fn write_value_at(&mut self, value: &Value, depth: usize) -> Result<(), Error> {
        if depth > MAX_NESTING_DEPTH {
            return Err(Error::Malformed("nesting exceeds maximum depth"));
        }
        match value {
            Value::Nil => self.write_nil(),
            Value::Bool(b) => self.write_bool(*b),
            Value::Int(n) => self.write_int(*n),
            Value::UInt(n) => self.write_uint(*n),
            Value::Float(f) => self.write_float(*f),
            Value::Str(s) => self.write_str(s),
            Value::Bin(b) => self.write_bin(b),
            Value::Array(items) => {
                self.write_array_len(items.len())?;
                for item in items {
                    self.write_value_at(item, depth + 1)?;
                }
                Ok(())
            }
            Value::Map(pairs) => {
                self.write_map_len(pairs.len())?;
                for (k, v) in pairs {
                    self.write_value_at(k, depth + 1)?;
                    self.write_value_at(v, depth + 1)?;
                }
                Ok(())
            }
            Value::Sym(name) => self.write_sym(name),
            Value::Handle(id) => self.write_handle(*id),
        }
    }

    // One value at a time, for an endpoint that writes its own objects
    // straight to the bytes. Such a caller owns the nesting bound and writes
    // exactly as many values as each length it declares. rmp casts a length
    // to `u32` unchecked, so each is checked first.

    pub fn write_nil(&mut self) -> Result<(), Error> {
        write_nil(&mut self.buf).map_err(|_| Error::Truncated)
    }

    pub fn write_bool(&mut self, value: bool) -> Result<(), Error> {
        write_bool(&mut self.buf, value).map_err(|_| Error::Truncated)
    }

    pub fn write_int(&mut self, value: i64) -> Result<(), Error> {
        write_sint(&mut self.buf, value)
            .map(|_| ())
            .map_err(|_| Error::Truncated)
    }

    pub fn write_uint(&mut self, value: u64) -> Result<(), Error> {
        write_uint(&mut self.buf, value)
            .map(|_| ())
            .map_err(|_| Error::Truncated)
    }

    pub fn write_float(&mut self, value: f64) -> Result<(), Error> {
        write_f64(&mut self.buf, value).map_err(|_| Error::Truncated)
    }

    pub fn write_str(&mut self, text: &str) -> Result<(), Error> {
        u32::try_from(text.len()).map_err(|_| Error::PayloadTooLarge)?;
        write_str(&mut self.buf, text).map_err(|_| Error::Truncated)
    }

    pub fn write_bin(&mut self, bytes: &[u8]) -> Result<(), Error> {
        u32::try_from(bytes.len()).map_err(|_| Error::PayloadTooLarge)?;
        write_bin(&mut self.buf, bytes).map_err(|_| Error::Truncated)
    }

    pub fn write_array_len(&mut self, len: usize) -> Result<(), Error> {
        let len = u32::try_from(len).map_err(|_| Error::PayloadTooLarge)?;
        write_array_len(&mut self.buf, len)
            .map(|_| ())
            .map_err(|_| Error::Truncated)
    }

    pub fn write_map_len(&mut self, len: usize) -> Result<(), Error> {
        let len = u32::try_from(len).map_err(|_| Error::PayloadTooLarge)?;
        write_map_len(&mut self.buf, len)
            .map(|_| ())
            .map_err(|_| Error::Truncated)
    }

    pub fn write_sym(&mut self, name: &str) -> Result<(), Error> {
        let bytes = name.as_bytes();
        let len = u32::try_from(bytes.len()).map_err(|_| Error::PayloadTooLarge)?;
        write_ext_meta(&mut self.buf, len, EXT_SYMBOL).map_err(|_| Error::Truncated)?;
        self.buf.extend_from_slice(bytes);
        Ok(())
    }

    pub fn write_handle(&mut self, id: u32) -> Result<(), Error> {
        if id == 0 || id > MAX_HANDLE_ID {
            return Err(Error::InvalidHandle);
        }
        write_ext_meta(&mut self.buf, 4, EXT_HANDLE).map_err(|_| Error::Truncated)?;
        self.buf.extend_from_slice(&id.to_be_bytes());
        Ok(())
    }
}

/// A wire value object that encodes itself to its kobako-codec bytes.
/// Implemented by every payload document the codec carries — the
/// invocation `payload::Arguments` today — which is why the trait
/// lives here at the codec tier rather than under `payload`. A schema
/// built on this codec implements it for its own documents too; the
/// trait is graded stable, so its signature changes only with this
/// crate's version increment. It is the
/// Rust-native expression of the contract the Ruby host gets via duck
/// typing (`#encode` on each value object). The value object's own
/// invariants are the contract; this does not re-validate the shape.
/// Faults surface as `Error` — the same type the byte-level codec
/// raises — so a value object is encoded as a whole under one error
/// type.
pub trait Encode {
    fn encode(&self) -> Result<Vec<u8>, Error>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(v: &Value) -> Vec<u8> {
        Encoder::encode(v).expect("encode")
    }

    // @behavior WP-076
    #[test]
    fn encoder_starts_empty() {
        let enc = Encoder::new();
        assert!(enc.into_bytes().is_empty());
    }

    // @behavior WP-085
    #[test]
    fn ext_codes_match_spec() {
        assert_eq!(EXT_SYMBOL, 0x00);
        assert_eq!(EXT_HANDLE, 0x01);
    }

    // @behavior WP-086
    #[test]
    fn handle_id_cap_matches_spec() {
        assert_eq!(MAX_HANDLE_ID, (1u32 << 31) - 1);
    }

    // @behavior WP-037
    #[test]
    fn encoder_accepts_nesting_at_max_depth() {
        // The encode-side guard mirrors the decode-side boundary: a value
        // nested exactly to the cap must encode, so the two paths agree on
        // which structures are legal.
        let mut v = Value::Nil;
        for _ in 0..MAX_NESTING_DEPTH {
            v = Value::Array(vec![v]);
        }
        let mut enc = Encoder::new();
        assert!(
            enc.write_value(&v).is_ok(),
            "a value nested to the cap must encode, matching the decoder's accepted boundary"
        );
    }

    // @behavior WP-087
    #[test]
    fn encoder_rejects_nesting_past_max_depth() {
        // One level past the cap fails as a clean wire error instead of
        // recursing until the wasm stack overflows and hard-traps the guest
        // — the encode-side twin of decoder_rejects_nesting_past_max_depth.
        let mut v = Value::Nil;
        for _ in 0..(MAX_NESTING_DEPTH + 1) {
            v = Value::Array(vec![v]);
        }
        let mut enc = Encoder::new();
        assert_eq!(
            enc.write_value(&v),
            Err(Error::Malformed("nesting exceeds maximum depth"))
        );
    }

    // @behavior WP-058
    #[test]
    fn nil_encodes_as_c0() {
        assert_eq!(encode(&Value::Nil), vec![0xc0]);
    }

    // @behavior WP-084
    #[test]
    fn false_encodes_as_c2() {
        assert_eq!(encode(&Value::Bool(false)), vec![0xc2]);
    }

    // @behavior WP-083
    #[test]
    fn true_encodes_as_c3() {
        assert_eq!(encode(&Value::Bool(true)), vec![0xc3]);
    }

    // @behavior WP-071
    #[test]
    fn zero_encodes_as_00() {
        assert_eq!(encode(&Value::Int(0)), vec![0x00]);
    }

    // @behavior WP-060
    #[test]
    fn minus_one_encodes_as_ff() {
        assert_eq!(encode(&Value::Int(-1)), vec![0xff]);
    }

    // @behavior WP-072
    #[test]
    fn int_127_encodes_as_a_positive_fixint() {
        assert_eq!(encode(&Value::Int(127)), vec![0x7f]);
    }

    // @behavior WP-073
    #[test]
    fn int_minus_32_encodes_as_a_negative_fixint() {
        assert_eq!(encode(&Value::Int(-32)), vec![0xe0]);
    }

    // @behavior WP-067
    #[test]
    fn an_empty_string_encodes_as_a0() {
        assert_eq!(encode(&Value::Str(String::new())), vec![0xa0]);
    }

    // @behavior WP-069
    #[test]
    fn an_empty_array_encodes_as_90() {
        assert_eq!(encode(&Value::Array(Vec::new())), vec![0x90]);
    }

    // @behavior WP-070
    #[test]
    fn an_empty_map_encodes_as_80() {
        assert_eq!(encode(&Value::Map(Vec::new())), vec![0x80]);
    }

    // @behavior WP-065
    #[test]
    fn handle_one_encodes_as_a_fixext4() {
        assert_eq!(
            encode(&Value::Handle(1)),
            vec![0xd6, 0x01, 0x00, 0x00, 0x00, 0x01]
        );
    }

    // @behavior WP-066
    #[test]
    fn the_highest_handle_encodes_as_a_fixext4_of_7fffffff() {
        assert_eq!(
            encode(&Value::Handle(MAX_HANDLE_ID)),
            vec![0xd6, 0x01, 0x7f, 0xff, 0xff, 0xff]
        );
    }

    // @behavior WP-063
    #[test]
    fn an_empty_symbol_encodes_as_an_ext8_of_zero_length() {
        // `c7 00 00` is the empty Symbol: ext 8, zero length, ext type 0x00.
        assert_eq!(encode(&Value::Sym(String::new())), vec![0xc7, 0x00, 0x00]);
    }

    // @behavior WP-064
    #[test]
    fn a_five_byte_symbol_encodes_as_an_ext8() {
        let bytes = encode(&Value::Sym("hello".into()));
        // `c7 05 00 'h' 'e' 'l' 'l' 'o'`
        assert_eq!(bytes, vec![0xc7, 0x05, 0x00, b'h', b'e', b'l', b'l', b'o']);
    }

    // @behavior WP-088
    #[test]
    fn an_int_takes_the_narrowest_frame_at_each_boundary() {
        assert_eq!(encode(&Value::Int(127))[0], 0x7f);
        assert_eq!(encode(&Value::Int(128))[0], 0xcc);
        assert_eq!(encode(&Value::Int(256))[0], 0xcd);
        assert_eq!(encode(&Value::Int(65_536))[0], 0xce);
        assert_eq!(encode(&Value::Int(0x1_0000_0000))[0], 0xcf);
        assert_eq!(encode(&Value::Int(-32))[0], 0xe0);
        assert_eq!(encode(&Value::Int(-33))[0], 0xd0);
        assert_eq!(encode(&Value::Int(-129))[0], 0xd1);
        assert_eq!(encode(&Value::Int(-32_769))[0], 0xd2);
        assert_eq!(encode(&Value::Int(-2_147_483_649))[0], 0xd3);
    }

    // @behavior WP-089
    #[test]
    fn narrowest_uint_max_uses_uint64() {
        assert_eq!(encode(&Value::UInt(u64::MAX))[0], 0xcf);
    }

    // @behavior WP-090
    #[test]
    fn a_string_takes_the_narrowest_frame_at_each_boundary() {
        assert_eq!(encode(&Value::Str("a".repeat(31)))[0], 0xbf);
        assert_eq!(encode(&Value::Str("a".repeat(32)))[0], 0xd9);
        assert_eq!(encode(&Value::Str("a".repeat(256)))[0], 0xda);
        assert_eq!(encode(&Value::Str("a".repeat(65_536)))[0], 0xdb);
    }

    // @behavior WP-091
    #[test]
    fn a_binary_takes_the_narrowest_frame_at_each_boundary() {
        assert_eq!(encode(&Value::Bin(vec![0u8; 255]))[0], 0xc4);
        assert_eq!(encode(&Value::Bin(vec![0u8; 256]))[0], 0xc5);
        assert_eq!(encode(&Value::Bin(vec![0u8; 65_536]))[0], 0xc6);
    }

    // @behavior WP-092
    #[test]
    fn an_array_takes_the_narrowest_frame_at_each_boundary() {
        assert_eq!(encode(&Value::Array(vec![Value::Nil; 15]))[0], 0x9f);
        assert_eq!(encode(&Value::Array(vec![Value::Nil; 16]))[0], 0xdc);
    }

    // @behavior WP-093
    #[test]
    fn a_map_takes_the_narrowest_frame_at_each_boundary() {
        let m15: Vec<(Value, Value)> = (0..15).map(|i| (Value::Int(i), Value::Nil)).collect();
        assert_eq!(encode(&Value::Map(m15))[0], 0x8f);
        let m16: Vec<(Value, Value)> = (0..16).map(|i| (Value::Int(i), Value::Nil)).collect();
        assert_eq!(encode(&Value::Map(m16))[0], 0xde);
    }

    // @behavior WP-096
    #[test]
    fn encode_handle_outside_id_range_returns_invalid_handle() {
        // The encoder refuses to emit what the decoder would reject, so
        // an invalid Handle value fails at its origin, not at the peer.
        assert_eq!(
            Encoder::encode(&Value::Handle(0)),
            Err(Error::InvalidHandle)
        );
        assert_eq!(
            Encoder::encode(&Value::Handle(MAX_HANDLE_ID + 1)),
            Err(Error::InvalidHandle)
        );
    }
}
