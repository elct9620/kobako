//! A schema a host owns, built on the codec's byte-level reads and writes:
//! the values these tests exchange with the bundled guest, and nothing the
//! SDK's own value tree adds.

use kobako_codec::msgpack::codec::{Build, Decoder, Encoder, Error};

/// What the guest answers, as far as these tests read it.
#[derive(Debug, Clone, PartialEq)]
pub enum Plain {
    Nil,
    Int(i64),
    Str(String),
    List(Vec<Plain>),
    Map(Vec<(Plain, Plain)>),
    /// Any other type, by name; these tests never expect one.
    Other(&'static str),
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
    Decoder::new(bytes).read_sole_into(&mut PlainBuild)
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
        Plain::Other(_) => Err(Error::InvalidType),
    }
}

struct PlainBuild;

impl Build for PlainBuild {
    type Value = Plain;
    type Array = Vec<Plain>;
    type Map = Vec<(Plain, Plain)>;

    fn nil(&mut self) -> Plain {
        Plain::Nil
    }
    fn bool(&mut self, _: bool) -> Plain {
        Plain::Other("bool")
    }
    fn int(&mut self, value: i64) -> Plain {
        Plain::Int(value)
    }
    fn uint(&mut self, value: u64) -> Plain {
        i64::try_from(value).map_or(Plain::Other("uint"), Plain::Int)
    }
    fn float(&mut self, _: f64) -> Plain {
        Plain::Other("float")
    }
    fn str(&mut self, text: &str) -> Plain {
        Plain::Str(text.to_owned())
    }
    fn bin(&mut self, _: &[u8]) -> Plain {
        Plain::Other("bin")
    }
    fn sym(&mut self, _: &str) -> Plain {
        Plain::Other("sym")
    }
    fn handle(&mut self, _: u32) -> Plain {
        Plain::Other("handle")
    }
    fn array(&mut self, capacity: usize) -> Vec<Plain> {
        Vec::with_capacity(capacity)
    }
    fn push(&mut self, array: &mut Vec<Plain>, item: Plain) {
        array.push(item);
    }
    fn end_array(&mut self, array: Vec<Plain>) -> Plain {
        Plain::List(array)
    }
    fn map(&mut self, capacity: usize) -> Vec<(Plain, Plain)> {
        Vec::with_capacity(capacity)
    }
    fn insert(&mut self, map: &mut Vec<(Plain, Plain)>, key: Plain, value: Plain) {
        map.push((key, value));
    }
    fn end_map(&mut self, map: Vec<(Plain, Plain)>) -> Plain {
        Plain::Map(map)
    }
}
