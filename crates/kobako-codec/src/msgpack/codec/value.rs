//! A value tree the codec's own tests read into and write from, so a case
//! states its input and its answer as one value.

use super::{cautious, Decoder, Encoder, Error, MapAccess, SeqAccess, Visitor};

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
    Sym(String),
    Handle(u32),
}

/// Reading a whole `Value` from a `Decoder`.
pub trait ReadValue {
    fn read_value(&mut self) -> Result<Value, Error>;
    fn read_sole_value(&mut self) -> Result<Value, Error>;
}

impl ReadValue for Decoder<'_> {
    fn read_value(&mut self) -> Result<Value, Error> {
        self.read(ValueVisitor)
    }
    fn read_sole_value(&mut self) -> Result<Value, Error> {
        let value = self.read(ValueVisitor)?;
        self.end()?;
        Ok(value)
    }
}

pub fn write_value(encoder: &mut Encoder, value: &Value) -> Result<(), Error> {
    match value {
        Value::Nil => encoder.write_nil(),
        Value::Bool(b) => encoder.write_bool(*b),
        Value::Int(n) => encoder.write_int(*n),
        Value::UInt(n) => encoder.write_uint(*n),
        Value::Float(f) => encoder.write_float(*f),
        Value::Str(s) => encoder.write_str(s),
        Value::Bin(b) => encoder.write_bin(b),
        Value::Array(items) => {
            encoder.write_array_len(items.len())?;
            items.iter().try_for_each(|item| write_value(encoder, item))
        }
        Value::Map(pairs) => {
            encoder.write_map_len(pairs.len())?;
            pairs.iter().try_for_each(|(key, value)| {
                write_value(encoder, key)?;
                write_value(encoder, value)
            })
        }
        Value::Sym(name) => encoder.write_sym(name),
        Value::Handle(id) => encoder.write_handle(*id),
    }
}

pub fn encode(value: &Value) -> Result<Vec<u8>, Error> {
    let mut encoder = Encoder::new();
    write_value(&mut encoder, value)?;
    Ok(encoder.into_bytes())
}

#[derive(Clone, Copy)]
struct ValueVisitor;

impl Visitor for ValueVisitor {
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
        let mut items = Vec::with_capacity(cautious::<Value>(seq.size_hint()));
        while let Some(item) = seq.next_element_seed(self)? {
            items.push(item);
        }
        Ok(Value::Array(items))
    }
    fn visit_map<A: MapAccess>(self, mut map: A) -> Result<Value, Error> {
        let mut pairs = Vec::with_capacity(cautious::<(Value, Value)>(map.size_hint()));
        while let Some(key) = map.next_key_seed(self)? {
            pairs.push((key, map.next_value_seed(self)?));
        }
        Ok(Value::Map(pairs))
    }
}
