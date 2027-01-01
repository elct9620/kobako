//! MessagePack ↔ mruby values, the walks beneath `super::MsgpackCodec`.
//!
//! Each direction makes the other side's form once, with no `CodecValue`
//! tree between: a write walks mruby values straight into an `Encoder`,
//! and a read builds mruby objects straight from the bytes through
//! `MrbVisitor`.
//!
//! The write is the single guest→host value walk, shared by the `#eval` /
//! `#run` outcome, the yield-block result, and the dispatch Call args and
//! kwargs. A value with no wire representation refuses the whole write,
//! never coerced through `Object#to_s`: the outcome caller emits a Panic
//! envelope, the yield caller an error Yield Reply, and the dispatch caller
//! raises at the guest call site.

use std::cell::Cell;

use crate::codec::CodecError;
use crate::runtime::Kobako;
use beni::prelude::*;
use beni::value::qnil;
use beni::{Float, ForEach, Integer, IntoValue, RArray, RHash, RString, Symbol, Value};
use kobako_codec::msgpack::{Encoder, Error, MapAccess, SeqAccess, Visitor, cautious};

// The write caps at the same depth the decoder enforces; the constant lives
// in `kobako-codec` so the two guest walks share one bound.
use kobako_codec::msgpack::MAX_NESTING_DEPTH;

/// How deep a dispatch argument already sits: in the `[args, kwargs]` frame,
/// and in its args or its kwargs.
const ARGUMENT_DEPTH: usize = 2;

/// Why a write stopped.
enum WriteError {
    /// mruby raised as the walk read a value.
    Raised(beni::Error),
    /// A value inside has no wire representation.
    Unrepresentable,
    /// The encoder refused a value it was handed.
    Codec,
}

impl From<Error> for WriteError {
    fn from(_: Error) -> Self {
        WriteError::Codec
    }
}

impl From<beni::Error> for WriteError {
    fn from(error: beni::Error) -> Self {
        WriteError::Raised(error)
    }
}

impl WriteError {
    /// Phrase the error against `value`, the value the caller handed over.
    fn into_codec_error(self, kobako: &Kobako, value: Value) -> CodecError {
        match self {
            WriteError::Raised(error) => CodecError::Raised(error),
            WriteError::Unrepresentable => CodecError::unrepresentable(kobako, value),
            WriteError::Codec => CodecError::Malformed,
        }
    }
}

impl Kobako {
    /// Encode one guest value as a sole payload value, after the bytes
    /// `message` holds.
    pub(crate) fn encode_value(
        &self,
        value: Value,
        message: Vec<u8>,
    ) -> Result<Vec<u8>, CodecError> {
        let mut encoder = Encoder::from(message);
        self.write_at(&mut encoder, value, 0)
            .map_err(|err| err.into_codec_error(self, value))?;
        Ok(encoder.into_bytes())
    }

    /// Encode a dispatch Call's arguments as the 2-element `[args, kwargs]`
    /// frame. An explicit `{...}` Hash literal in `rest` stays positional,
    /// matching Ruby 3 call semantics. The first argument, keyword value, or
    /// keyword name with no representation is the one reported.
    pub(crate) fn encode_call_arguments(
        &self,
        rest: &[Value],
        kwargs: RHash,
        message: Vec<u8>,
    ) -> Result<Vec<u8>, CodecError> {
        let mut encoder = Encoder::from(message);
        let to_error = |_| CodecError::Malformed;
        encoder.write_array_len(2).map_err(to_error)?;
        encoder.write_array_len(rest.len()).map_err(to_error)?;
        for &arg in rest {
            self.write_at(&mut encoder, arg, ARGUMENT_DEPTH)
                .map_err(|err| err.into_codec_error(self, arg))?;
        }
        encoder.write_map_len(kwargs.len()).map_err(to_error)?;
        let mut first_error = None;
        let iteration = kwargs.foreach(self.mrb(), |key: Value, value: Value| {
            match self.write_kwarg(&mut encoder, key, value) {
                Ok(()) => Ok(ForEach::Continue),
                Err(err) => {
                    first_error = Some(err);
                    Ok(ForEach::Stop)
                }
            }
        });
        if let Some(err) = first_error {
            return Err(err);
        }
        iteration?;
        Ok(encoder.into_bytes())
    }

    /// A kwargs name rides as a Symbol (ext 0x00), whose payload the wire
    /// requires to be UTF-8, so a Symbol or String key reads its own bytes.
    /// A non-UTF-8 name, or a key of any other class, has no representation.
    /// The value is judged before the name, so a pair failing both reports
    /// its value.
    fn write_kwarg(
        &self,
        encoder: &mut Encoder,
        key: Value,
        value: Value,
    ) -> Result<(), CodecError> {
        let name = self.key_name_of(key)?;
        if let Some(name) = &name {
            encoder.write_sym(name).map_err(|_| CodecError::Malformed)?;
        }
        self.write_at(encoder, value, ARGUMENT_DEPTH)
            .map_err(|err| err.into_codec_error(self, value))?;
        match name {
            Some(_) => Ok(()),
            None => Err(CodecError::unrepresentable(self, key)),
        }
    }

    fn key_name_of(&self, key: Value) -> Result<Option<String>, beni::Error> {
        if let Some(symbol) = Symbol::from_value(key) {
            return name_of(self, symbol);
        }
        Ok(RString::from_value(key).and_then(|key| {
            // SAFETY: the bytes are copied out before any other mruby call.
            String::from_utf8(unsafe { key.as_slice(self.mrb()) }.to_vec()).ok()
        }))
    }

    /// Write `value` and everything inside it, or refuse at the first value
    /// with no wire representation, a collection nested past
    /// `MAX_NESTING_DEPTH` included (a reference cycle necessarily is).
    ///
    /// A String, Array, or Hash must be an instance of exactly that built-in
    /// class: the class proves the layout the read relies on, where a name
    /// would not, since a class takes the name of the constant it is
    /// assigned to and the guest chooses that.
    fn write_at(
        &self,
        encoder: &mut Encoder,
        value: Value,
        depth: usize,
    ) -> Result<(), WriteError> {
        let mrb = self.mrb();
        // Scalar leaves downcast through the safe `FromValue` seam.
        if let Some(int) = Integer::from_value(value) {
            return match int.to_i64(mrb) {
                Ok(n) => Ok(encoder.write_sint(n)?),
                // msgpack's two integer families together reach from −2⁶³ to
                // 2⁶⁴−1, so a guest Integer outside both has no wire form.
                Err(_) => match int.to_u64(mrb) {
                    Ok(n) => Ok(encoder.write_uint(n)?),
                    Err(_) => Err(WriteError::Unrepresentable),
                },
            };
        }
        if let Some(f) = Float::from_value(value) {
            return Ok(encoder.write_f64(f.to_f64())?);
        }
        if value.is_nil() {
            return Ok(encoder.write_nil()?);
        }
        if value.is_instance_of(mrb, mrb.class_true_class()) {
            return Ok(encoder.write_bool(true)?);
        }
        if value.is_instance_of(mrb, mrb.class_false_class()) {
            return Ok(encoder.write_bool(false)?);
        }
        if let Some(symbol) = Symbol::from_value(value) {
            let name = name_of(self, symbol)?.ok_or(WriteError::Unrepresentable)?;
            return Ok(encoder.write_sym(&name)?);
        }
        // A Capability Handle the guest received earlier this invocation is
        // wire-representable: re-emit it as ext 0x01 so the host restores the
        // original object. Asked by identity, as the dispatch seam asks it of
        // a receiver; id 0 means a missing or forged ivar, so it is
        // unrepresentable rather than a wire-violation Handle.
        if self.is_handle(value) {
            return match self.handle_id_of(value) {
                0 => Err(WriteError::Unrepresentable),
                id => Ok(encoder.write_handle(id)?),
            };
        }
        if value.is_instance_of(mrb, mrb.class_string()) {
            let string = RString::from_value(value).ok_or(WriteError::Unrepresentable)?;
            // SAFETY: the slice is consumed by the encoder before any other
            // mruby call could move or free the string's buffer.
            let bytes = unsafe { string.as_slice(mrb) };
            // mruby carries no encoding tag, so validity is the only rule:
            // UTF-8 bytes ride as `str`, any other as `bin`.
            return Ok(match core::str::from_utf8(bytes) {
                Ok(text) => encoder.write_str(text),
                Err(_) => encoder.write_bin(bytes),
            }?);
        }
        if depth >= MAX_NESTING_DEPTH {
            return Err(WriteError::Unrepresentable);
        }
        if value.is_instance_of(mrb, mrb.class_array()) {
            let array = RArray::from_value(value).ok_or(WriteError::Unrepresentable)?;
            let items = array.iter(mrb);
            encoder.write_array_len(items.len())?;
            for item in items {
                self.write_at(encoder, item, depth + 1)?;
            }
            return Ok(());
        }
        if value.is_instance_of(mrb, mrb.class_hash()) {
            let hash = RHash::from_value(value).ok_or(WriteError::Unrepresentable)?;
            encoder.write_map_len(hash.len())?;
            let mut first_error = None;
            let iteration = hash.foreach(mrb, |key: Value, item: Value| {
                // Keys flow through the same walk, so a `Symbol` key and a
                // `String` key keep distinct encodings.
                match self
                    .write_at(encoder, key, depth + 1)
                    .and_then(|()| self.write_at(encoder, item, depth + 1))
                {
                    Ok(()) => Ok(ForEach::Continue),
                    Err(err) => {
                        first_error = Some(err);
                        Ok(ForEach::Stop)
                    }
                }
            });
            return match first_error {
                Some(err) => Err(err),
                None => Ok(iteration?),
            };
        }
        Err(WriteError::Unrepresentable)
    }
}

/// The name rides as ext 0x00, which must be UTF-8; reading the bytes
/// rather than rendering is what makes a non-UTF-8 name detectable at all.
fn name_of(kobako: &Kobako, symbol: Symbol) -> Result<Option<String>, beni::Error> {
    Ok(String::from_utf8(symbol.name_bytes(kobako.mrb())?).ok())
}

/// What mruby raised as a decode made its values, kept beside the decode
/// since a `kobako_codec` error holds no exception.
#[derive(Default)]
pub(crate) struct ErrorCell(Cell<Option<beni::Error>>);

impl ErrorCell {
    /// Why the decode that stopped with an error did: what mruby raised, or
    /// bytes it could not read.
    pub(crate) fn into_codec_error(self) -> CodecError {
        self.0
            .into_inner()
            .map_or(CodecError::Malformed, CodecError::Raised)
    }
}

/// Makes mruby objects straight from the wire bytes, so a decode makes each
/// guest value once.
#[derive(Clone, Copy)]
pub(crate) struct MrbVisitor<'k> {
    kobako: &'k Kobako,
    error: &'k ErrorCell,
}

impl<'k> MrbVisitor<'k> {
    pub(crate) fn new(kobako: &'k Kobako, error: &'k ErrorCell) -> Self {
        Self { kobako, error }
    }

    /// What mruby made, or the decode stopped with what it raised recorded.
    fn record_error<T>(self, result: Result<T, beni::Error>) -> Result<T, Error> {
        result.map_err(|error| {
            self.error.0.set(Some(error));
            Error::PayloadTooLarge
        })
    }
}

impl Visitor for MrbVisitor<'_> {
    type Value = Value;

    fn visit_unit(self) -> Result<Value, Error> {
        Ok(qnil().as_value())
    }
    fn visit_bool(self, value: bool) -> Result<Value, Error> {
        Ok(value.into_value(self.kobako.mrb()))
    }
    fn visit_i64(self, value: i64) -> Result<Value, Error> {
        Ok(value.into_value(self.kobako.mrb()))
    }
    fn visit_u64(self, value: u64) -> Result<Value, Error> {
        Ok(value.into_value(self.kobako.mrb()))
    }
    fn visit_f64(self, value: f64) -> Result<Value, Error> {
        Ok(value.into_value(self.kobako.mrb()))
    }
    fn visit_str(self, text: &str) -> Result<Value, Error> {
        self.visit_bytes(text.as_bytes())
    }
    fn visit_bytes(self, bytes: &[u8]) -> Result<Value, Error> {
        Ok(self
            .record_error(self.kobako.mrb().str_new(bytes))?
            .as_value())
    }
    fn visit_sym(self, name: &str) -> Result<Value, Error> {
        let mrb = self.kobako.mrb();
        // A name past mruby's symbol length limit degrades to the String.
        if name.len() >= usize::from(u16::MAX) {
            return self.visit_bytes(name.as_bytes());
        }
        Ok(self
            .record_error(mrb.intern(name.as_bytes()))?
            .into_value(mrb))
    }
    fn visit_handle(self, id: u32) -> Result<Value, Error> {
        Ok(self.kobako.mint_handle(id))
    }
    fn visit_seq<A: SeqAccess>(self, mut seq: A) -> Result<Value, Error> {
        let mrb = self.kobako.mrb();
        let array = self.record_error(mrb.ary_new_capa(cautious::<Value>(seq.size_hint())))?;
        while let Some(item) = seq.next_element_seed(self)? {
            self.record_error(array.push(mrb, item))?;
        }
        Ok(array.as_value())
    }
    fn visit_map<A: MapAccess>(self, mut map: A) -> Result<Value, Error> {
        let mrb = self.kobako.mrb();
        let hash = mrb.hash_new();
        while let Some(key) = map.next_key_seed(self)? {
            let value = map.next_value_seed(self)?;
            self.record_error(hash.aset(mrb, key, value))?;
        }
        Ok(hash.as_value())
    }
}

/// Makes the elements of an array payload, building no array to hold them;
/// anything but an array is refused.
pub(crate) struct ElementsVisitor<'k>(pub(crate) MrbVisitor<'k>);

impl Visitor for ElementsVisitor<'_> {
    type Value = Vec<Value>;

    fn visit_seq<A: SeqAccess>(self, mut seq: A) -> Result<Vec<Value>, Error> {
        let mut items = Vec::with_capacity(cautious::<Value>(seq.size_hint()));
        while let Some(item) = seq.next_element_seed(self.0)? {
            items.push(item);
        }
        Ok(items)
    }
}
