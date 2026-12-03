//! A schema a host owns, built on the codec's byte-level reads and writes:
//! the values these tests exchange with the bundled guest, and nothing the
//! SDK's own value tree adds.

use kobako_codec::msgpack::codec::{Decoder, Encoder, Error, MapAccess, SeqAccess, Visitor};

/// What the guest answers, as far as these tests read it.
#[derive(Debug, Clone, PartialEq)]
pub enum Plain {
    Nil,
    Int(i64),
    Str(String),
    List(Vec<Plain>),
    Map(Vec<(Plain, Plain)>),
}

/// The bytes of a `run` or Call payload carrying `args` and no keywords.
pub fn arguments(args: &[Plain]) -> Vec<u8> {
    encode(&Plain::List(vec![
        Plain::List(args.to_vec()),
        Plain::Map(Vec::new()),
    ]))
}

/// The positional arguments a payload's bytes carry.
pub fn positional(bytes: &[u8]) -> Result<Vec<Plain>, Error> {
    match decode(bytes)? {
        Plain::List(mut frame) if frame.len() == 2 => match frame.swap_remove(0) {
            Plain::List(args) => Ok(args),
            _ => Err(Error::Malformed("payload args must be an array")),
        },
        _ => Err(Error::Malformed("a payload must be args and kwargs")),
    }
}

pub fn encode(value: &Plain) -> Vec<u8> {
    let mut encoder = Encoder::new();
    write(&mut encoder, value).expect("these tests write only values the codec carries");
    encoder.into_bytes()
}

pub fn decode(bytes: &[u8]) -> Result<Plain, Error> {
    let mut decoder = Decoder::new(bytes);
    let value = decoder.read(PlainVisitor)?;
    decoder.end()?;
    Ok(value)
}

fn write(encoder: &mut Encoder, value: &Plain) -> Result<(), Error> {
    match value {
        Plain::Nil => encoder.write_nil(),
        Plain::Int(n) => encoder.write_int(*n),
        Plain::Str(text) => encoder.write_str(text),
        Plain::List(items) => {
            encoder.write_array_len(items.len())?;
            items.iter().try_for_each(|item| write(encoder, item))
        }
        Plain::Map(pairs) => {
            encoder.write_map_len(pairs.len())?;
            pairs.iter().try_for_each(|(key, value)| {
                write(encoder, key)?;
                write(encoder, value)
            })
        }
    }
}

/// Makes a `Plain` of each value the decoder reads; any other type is
/// refused, as these tests never expect one.
#[derive(Clone, Copy)]
struct PlainVisitor;

impl Visitor for PlainVisitor {
    type Value = Plain;

    fn visit_unit(self) -> Result<Plain, Error> {
        Ok(Plain::Nil)
    }
    fn visit_i64(self, value: i64) -> Result<Plain, Error> {
        Ok(Plain::Int(value))
    }
    fn visit_str(self, text: &str) -> Result<Plain, Error> {
        Ok(Plain::Str(text.to_owned()))
    }
    fn visit_seq<A: SeqAccess>(self, mut seq: A) -> Result<Plain, Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(self)? {
            items.push(item);
        }
        Ok(Plain::List(items))
    }
    fn visit_map<A: MapAccess>(self, mut map: A) -> Result<Plain, Error> {
        let mut pairs = Vec::new();
        while let Some(key) = map.next_key_seed(self)? {
            pairs.push((key, map.next_value_seed(self)?));
        }
        Ok(Plain::Map(pairs))
    }
}
