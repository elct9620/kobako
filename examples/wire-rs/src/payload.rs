//! The payload half: what this host makes of the bytes inside a Call and
//! an Outcome, under the MessagePack schema the Ruby gem speaks.
//!
//! `kobako-codec` hands each value it reads to a `Visitor`, and the visitor
//! builds whatever the host keeps; there is no value tree in between. This
//! host keeps three things, so it has three visitors:
//!
//!   * `Raw`, one value as its own bytes. The store keeps what the guest
//!     sent and answers with it unread, so a value it never inspects is
//!     never turned into anything else;
//!   * `Arguments`, the `[args, kwargs]` frame a Call carries, each argument
//!     kept as `Raw` until a method decides what it must be;
//!   * `Inspect`, one value written straight into the Ruby `#inspect` text
//!     the readout prints.

use kobako_codec::msgpack::{
    cautious, Decode, Decoder, Encoder, Error, MapAccess, SeqAccess, Visitor,
};

/// One payload value kept as its own bytes.
#[derive(Clone, Debug)]
pub struct Raw(Vec<u8>);

impl Raw {
    pub fn nil() -> Self {
        Self::written(Encoder::write_nil).expect("nil always writes")
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }

    /// The text this value holds, if it is a String.
    pub fn text(&self) -> Option<String> {
        Decoder::new(&self.0).read(Text).ok()
    }

    /// This value as Ruby's `#inspect` writes it.
    pub fn inspect(&self) -> String {
        inspect(&self.0).unwrap_or_else(|err| format!("<unreadable: {err}>"))
    }

    fn written(write: impl FnOnce(&mut Encoder) -> Result<(), Error>) -> Result<Self, Error> {
        let mut encoder = Encoder::new();
        write(&mut encoder)?;
        Ok(Raw(encoder.into_bytes()))
    }

    /// A collection: its header, then each member's bytes as they were kept.
    fn collection(header: Raw, members: Vec<Raw>) -> Raw {
        let mut bytes = header.0;
        members
            .into_iter()
            .for_each(|member| bytes.extend(member.0));
        Raw(bytes)
    }
}

impl Decode for Raw {
    fn decode(decoder: &mut Decoder<'_>) -> Result<Self, Error> {
        decoder.read(RawVisitor)
    }
}

/// Writes each value it is handed back as bytes. A collection's length is
/// written once its members are read, so the header counts what arrived.
#[derive(Clone, Copy)]
struct RawVisitor;

impl Visitor for RawVisitor {
    type Value = Raw;

    fn visit_unit(self) -> Result<Raw, Error> {
        Raw::written(Encoder::write_nil)
    }
    fn visit_bool(self, value: bool) -> Result<Raw, Error> {
        Raw::written(|encoder| encoder.write_bool(value))
    }
    fn visit_i64(self, value: i64) -> Result<Raw, Error> {
        Raw::written(|encoder| encoder.write_sint(value))
    }
    fn visit_u64(self, value: u64) -> Result<Raw, Error> {
        Raw::written(|encoder| encoder.write_uint(value))
    }
    fn visit_f64(self, value: f64) -> Result<Raw, Error> {
        Raw::written(|encoder| encoder.write_f64(value))
    }
    fn visit_str(self, text: &str) -> Result<Raw, Error> {
        Raw::written(|encoder| encoder.write_str(text))
    }
    fn visit_bytes(self, bytes: &[u8]) -> Result<Raw, Error> {
        Raw::written(|encoder| encoder.write_bin(bytes))
    }
    fn visit_sym(self, name: &str) -> Result<Raw, Error> {
        Raw::written(|encoder| encoder.write_sym(name))
    }
    fn visit_handle(self, id: u32) -> Result<Raw, Error> {
        Raw::written(|encoder| encoder.write_handle(id))
    }
    fn visit_seq<A: SeqAccess>(self, mut seq: A) -> Result<Raw, Error> {
        let mut items = Vec::with_capacity(cautious::<Raw>(seq.size_hint()));
        while let Some(item) = seq.next_element_seed(self)? {
            items.push(item);
        }
        let header = Raw::written(|encoder| encoder.write_array_len(items.len()))?;
        Ok(Raw::collection(header, items))
    }
    fn visit_map<A: MapAccess>(self, mut map: A) -> Result<Raw, Error> {
        let mut members = Vec::with_capacity(cautious::<(Raw, Raw)>(map.size_hint()) * 2);
        while let Some(key) = map.next_key_seed(self)? {
            members.push(key);
            members.push(map.next_value_seed(self)?);
        }
        let header = Raw::written(|encoder| encoder.write_map_len(members.len() / 2))?;
        Ok(Raw::collection(header, members))
    }
}

/// The invocation arguments a Call carries: a 2-element array, the
/// positional arguments then the keyword arguments, whose keys are Symbols.
pub struct Arguments {
    pub args: Vec<Raw>,
    pub kwargs: Vec<(String, Raw)>,
}

impl Decode for Arguments {
    fn decode(decoder: &mut Decoder<'_>) -> Result<Self, Error> {
        decoder.read(Frame)
    }
}

struct Frame;

impl Visitor for Frame {
    type Value = Arguments;

    fn visit_seq<A: SeqAccess>(self, mut seq: A) -> Result<Arguments, Error> {
        const ARITY: Error =
            Error::Malformed("an invocation payload must be a 2-element array of args and kwargs");
        let args = seq.next_element_seed(Positional)?.ok_or(ARITY)?;
        let kwargs = seq.next_element_seed(Keywords)?.ok_or(ARITY)?;
        if seq.next_element_seed(RawVisitor)?.is_some() {
            return Err(ARITY);
        }
        Ok(Arguments { args, kwargs })
    }
}

struct Positional;

impl Visitor for Positional {
    type Value = Vec<Raw>;

    fn visit_seq<A: SeqAccess>(self, mut seq: A) -> Result<Vec<Raw>, Error> {
        let mut args = Vec::with_capacity(cautious::<Raw>(seq.size_hint()));
        while let Some(arg) = seq.next_element_seed(RawVisitor)? {
            args.push(arg);
        }
        Ok(args)
    }
}

struct Keywords;

impl Visitor for Keywords {
    type Value = Vec<(String, Raw)>;

    fn visit_map<A: MapAccess>(self, mut map: A) -> Result<Vec<(String, Raw)>, Error> {
        let mut kwargs = Vec::with_capacity(cautious::<(String, Raw)>(map.size_hint()));
        while let Some(name) = map.next_key_seed(SymbolName)? {
            kwargs.push((name, map.next_value_seed(RawVisitor)?));
        }
        Ok(kwargs)
    }
}

/// A keyword's name, which the wire carries as a Symbol and nothing else.
struct SymbolName;

impl Visitor for SymbolName {
    type Value = String;

    fn visit_sym(self, name: &str) -> Result<String, Error> {
        Ok(name.to_owned())
    }
}

struct Text;

impl Visitor for Text {
    type Value = String;

    fn visit_str(self, text: &str) -> Result<String, Error> {
        Ok(text.to_owned())
    }
}

/// The `#inspect` text of the one value `bytes` hold.
pub fn inspect(bytes: &[u8]) -> Result<String, Error> {
    let mut decoder = Decoder::new(bytes);
    let text = decoder.read(Inspect)?;
    decoder.end()?;
    Ok(text)
}

/// Writes each value it is handed as Ruby's `#inspect` would.
#[derive(Clone, Copy)]
struct Inspect;

impl Visitor for Inspect {
    type Value = String;

    fn visit_unit(self) -> Result<String, Error> {
        Ok("nil".to_string())
    }
    fn visit_bool(self, value: bool) -> Result<String, Error> {
        Ok(value.to_string())
    }
    fn visit_i64(self, value: i64) -> Result<String, Error> {
        Ok(value.to_string())
    }
    fn visit_u64(self, value: u64) -> Result<String, Error> {
        Ok(value.to_string())
    }
    fn visit_f64(self, value: f64) -> Result<String, Error> {
        Ok(value.to_string())
    }
    fn visit_str(self, text: &str) -> Result<String, Error> {
        Ok(format!("{text:?}"))
    }
    fn visit_bytes(self, bytes: &[u8]) -> Result<String, Error> {
        Ok(format!("<{} binary bytes>", bytes.len()))
    }
    fn visit_sym(self, name: &str) -> Result<String, Error> {
        Ok(format!(":{name}"))
    }
    fn visit_handle(self, id: u32) -> Result<String, Error> {
        Ok(format!("#<Kobako::Handle {id}>"))
    }
    fn visit_seq<A: SeqAccess>(self, mut seq: A) -> Result<String, Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(self)? {
            items.push(item);
        }
        Ok(format!("[{}]", items.join(", ")))
    }
    fn visit_map<A: MapAccess>(self, mut map: A) -> Result<String, Error> {
        let mut pairs = Vec::new();
        while let Some(key) = map.next_key_seed(self)? {
            pairs.push(format!("{key} => {}", map.next_value_seed(self)?));
        }
        Ok(format!("{{{}}}", pairs.join(", ")))
    }
}
