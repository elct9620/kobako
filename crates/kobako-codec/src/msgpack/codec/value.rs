//! A value tree the codec's own tests read into and write from, so a case
//! states its input and its answer as one value.

use super::{Build, Decoder, Encoder, Error};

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

/// Reading and writing a whole `Value`.
pub trait ValueIo {
    fn read_value(&mut self) -> Result<Value, Error>;
    fn read_sole_value(&mut self) -> Result<Value, Error>;
}

impl ValueIo for Decoder<'_> {
    fn read_value(&mut self) -> Result<Value, Error> {
        self.read_into(&mut Tree)
    }
    fn read_sole_value(&mut self) -> Result<Value, Error> {
        self.read_sole_into(&mut Tree)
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

struct Tree;

impl Build for Tree {
    type Value = Value;
    type Array = Vec<Value>;
    type Map = Vec<(Value, Value)>;

    fn nil(&mut self) -> Value {
        Value::Nil
    }
    fn bool(&mut self, value: bool) -> Value {
        Value::Bool(value)
    }
    fn int(&mut self, value: i64) -> Value {
        Value::Int(value)
    }
    fn uint(&mut self, value: u64) -> Value {
        Value::UInt(value)
    }
    fn float(&mut self, value: f64) -> Value {
        Value::Float(value)
    }
    fn str(&mut self, text: &str) -> Value {
        Value::Str(text.to_owned())
    }
    fn bin(&mut self, bytes: &[u8]) -> Value {
        Value::Bin(bytes.to_vec())
    }
    fn sym(&mut self, name: &str) -> Value {
        Value::Sym(name.to_owned())
    }
    fn handle(&mut self, id: u32) -> Value {
        Value::Handle(id)
    }
    fn array(&mut self, capacity: usize) -> Vec<Value> {
        Vec::with_capacity(capacity)
    }
    fn push(&mut self, array: &mut Vec<Value>, item: Value) {
        array.push(item);
    }
    fn end_array(&mut self, array: Vec<Value>) -> Value {
        Value::Array(array)
    }
    fn map(&mut self, capacity: usize) -> Vec<(Value, Value)> {
        Vec::with_capacity(capacity)
    }
    fn insert(&mut self, map: &mut Vec<(Value, Value)>, key: Value, value: Value) {
        map.push((key, value));
    }
    fn end_map(&mut self, map: Vec<(Value, Value)>) -> Value {
        Value::Map(map)
    }
}
