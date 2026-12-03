//! The value tree this overlay speaks, built from payload bytes and written
//! back through the codec's `Visitor` and `write_*` surface.

use kobako_codec::msgpack::codec::{
    Decode, Decoder, Encode, Encoder, Error, MapAccess, SeqAccess, Visitor, MAX_NESTING_DEPTH,
};

/// One value of this schema, restricted to the 11 types the kobako wire
/// carries.
///
/// Its variant set is this schema's type mapping — a byte-string family
/// apart from text, a signed / unsigned split, an ext code for a Symbol
/// and another for a Handle. A schema shaped the same way can reuse it;
/// one that is not (JSON has no byte string and no ext) cannot, and its
/// host implements `Receiver` and owns its own bytes instead.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Nil,
    Bool(bool),
    Int(i64),
    UInt(u64),
    Float(f64),
    Str(String),
    Bin(Vec<u8>),
    Array(Vec<Value>),
    Map(Vec<(Value, Value)>),
    /// A Symbol by its UTF-8 name; the empty `:""` is one too.
    Sym(String),
    Handle(u32),
}

impl Value {
    /// Read the next value `decoder` holds.
    pub fn read(decoder: &mut Decoder<'_>) -> Result<Value, Error> {
        decoder.read(Tree)
    }

    /// Read the one value `decoder` holds, refusing any bytes after it.
    pub fn read_sole(decoder: &mut Decoder<'_>) -> Result<Value, Error> {
        let value = decoder.read(Tree)?;
        decoder.end()?;
        Ok(value)
    }

    /// Append this value to what `encoder` has written, refusing one
    /// nested past `MAX_NESTING_DEPTH`, as the decoder does.
    pub fn write(&self, encoder: &mut Encoder) -> Result<(), Error> {
        self.write_at(encoder, 0)
    }

    fn write_at(&self, encoder: &mut Encoder, depth: usize) -> Result<(), Error> {
        if depth > MAX_NESTING_DEPTH {
            return Err(Error::Malformed("nesting exceeds maximum depth"));
        }
        match self {
            Value::Nil => encoder.write_nil(),
            Value::Bool(b) => encoder.write_bool(*b),
            Value::Int(n) => encoder.write_int(*n),
            Value::UInt(n) => encoder.write_uint(*n),
            Value::Float(f) => encoder.write_float(*f),
            Value::Str(s) => encoder.write_str(s),
            Value::Bin(b) => encoder.write_bin(b),
            Value::Array(items) => {
                encoder.write_array_len(items.len())?;
                items
                    .iter()
                    .try_for_each(|item| item.write_at(encoder, depth + 1))
            }
            Value::Map(pairs) => {
                encoder.write_map_len(pairs.len())?;
                pairs.iter().try_for_each(|(key, value)| {
                    key.write_at(encoder, depth + 1)?;
                    value.write_at(encoder, depth + 1)
                })
            }
            Value::Sym(name) => encoder.write_sym(name),
            Value::Handle(id) => encoder.write_handle(*id),
        }
    }
}

impl Encode for Value {
    fn encode(&self) -> Result<Vec<u8>, Error> {
        let mut encoder = Encoder::new();
        self.write(&mut encoder)?;
        Ok(encoder.into_bytes())
    }
}

impl Decode for Value {
    fn decode(bytes: &[u8]) -> Result<Self, Error> {
        Value::read_sole(&mut Decoder::new(bytes))
    }
}

/// Makes a `Value` of each value the decoder reads.
#[derive(Clone, Copy)]
struct Tree;

impl Visitor for Tree {
    type Value = Value;

    fn visit_unit(self) -> Result<Value, Error> {
        Ok(Value::Nil)
    }
    fn visit_bool(self, value: bool) -> Result<Value, Error> {
        Ok(Value::Bool(value))
    }
    fn visit_i64(self, value: i64) -> Result<Value, Error> {
        Ok(Value::Int(value))
    }
    fn visit_u64(self, value: u64) -> Result<Value, Error> {
        Ok(Value::UInt(value))
    }
    fn visit_f64(self, value: f64) -> Result<Value, Error> {
        Ok(Value::Float(value))
    }
    fn visit_str(self, text: &str) -> Result<Value, Error> {
        Ok(Value::Str(text.to_owned()))
    }
    fn visit_bytes(self, bytes: &[u8]) -> Result<Value, Error> {
        Ok(Value::Bin(bytes.to_vec()))
    }
    fn visit_sym(self, name: &str) -> Result<Value, Error> {
        Ok(Value::Sym(name.to_owned()))
    }
    fn visit_handle(self, id: u32) -> Result<Value, Error> {
        Ok(Value::Handle(id))
    }
    fn visit_seq<A: SeqAccess>(self, mut seq: A) -> Result<Value, Error> {
        let mut items = Vec::with_capacity(seq.size_hint().unwrap_or(0));
        while let Some(item) = seq.next_element_seed(self)? {
            items.push(item);
        }
        Ok(Value::Array(items))
    }
    fn visit_map<A: MapAccess>(self, mut map: A) -> Result<Value, Error> {
        let mut pairs = Vec::with_capacity(map.size_hint().unwrap_or(0));
        while let Some(key) = map.next_key_seed(self)? {
            pairs.push((key, map.next_value_seed(self)?));
        }
        Ok(Value::Map(pairs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nested(levels: usize) -> Value {
        (0..levels).fold(Value::Nil, |inner, _| Value::Array(vec![inner]))
    }

    // @behavior WP-095
    #[test]
    fn value_variants_cover_the_closed_wire_type_set() {
        let _ = Value::Nil;
        let _ = Value::Bool(true);
        let _ = Value::Int(-1);
        let _ = Value::UInt(u64::MAX);
        let _ = Value::Float(1.5);
        let _ = Value::Str(String::from("x"));
        let _ = Value::Bin(Vec::new());
        let _ = Value::Sym(String::from("x"));
        let _ = Value::Array(Vec::new());
        let _ = Value::Map(Vec::new());
        let _ = Value::Handle(1);
    }

    // @behavior WP-037
    #[test]
    fn a_value_nested_to_the_cap_round_trips() {
        // The write-side guard mirrors the read-side boundary, so the two
        // paths agree on which structures are legal.
        let value = nested(MAX_NESTING_DEPTH);
        assert_eq!(
            value.encode().and_then(|bytes| Value::decode(&bytes)),
            Ok(value),
            "a Value nested to the cap must be written and read back as it was"
        );
    }

    // @behavior WP-087
    #[test]
    fn a_value_nested_past_the_cap_is_refused() {
        // One level past the cap fails as a clean wire error instead of
        // recursing until the stack overflows.
        assert_eq!(
            nested(MAX_NESTING_DEPTH + 1).encode(),
            Err(Error::Malformed("nesting exceeds maximum depth")),
            "a value nested one past the cap must be refused before it is written"
        );
    }

    #[test]
    fn a_value_round_trips_through_its_bytes() {
        let value = Value::Map(vec![
            (Value::Sym("id".into()), Value::Int(-7)),
            (
                Value::Str("tags".into()),
                Value::Array(vec![Value::Bin(vec![0, 1]), Value::Handle(3)]),
            ),
        ]);
        assert_eq!(
            Value::decode(&value.encode().unwrap()),
            Ok(value),
            "a Value must read back from the bytes it wrote"
        );
    }
}
