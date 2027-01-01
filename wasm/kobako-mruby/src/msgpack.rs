//! The MessagePack payload codec — kobako's default schema for the
//! mruby guest, and what the bundled Guest Binary speaks.
//!
//! This is the whole of the guest's MessagePack surface: the transport
//! tier routes a Call without reading its payload, so a shell that names a
//! different `MrbGuest::Codec` leaves every byte below untouched. The
//! mruby ↔ wire value walk lives in the sibling `convert` module; this
//! file is the codec's own face, framing those values into the payload
//! positions the wire contract defines.

mod convert;

use convert::{ElementsVisitor, ErrorCell, MrbVisitor};

use beni::{ForEach, FromValue, RArray, RHash, Symbol, Value};
use kobako_codec::msgpack::{Decoder, Error, Visitor};

use crate::codec::{Arguments, CodecError, PayloadCodec};
use crate::runtime::Kobako;

/// kobako's default payload codec.
pub struct MsgpackCodec;

impl PayloadCodec for MsgpackCodec {
    fn encode_call_arguments(
        kobako: &Kobako,
        rest: &[Value],
        kwargs: RHash,
        message: Vec<u8>,
    ) -> Result<Vec<u8>, CodecError> {
        kobako.encode_call_arguments(rest, kwargs, message)
    }

    /// A Run payload is the 2-element `[args, kwargs]` frame, its keyword
    /// names all Symbols.
    fn decode_run_arguments(kobako: &Kobako, bytes: &[u8]) -> Result<Arguments, CodecError> {
        let mrb = kobako.mrb();
        let frame = RArray::from_value(read_value(kobako, bytes)?).ok_or(CodecError::Malformed)?;
        let [args, kwargs] = frame
            .to_array::<Value, 2>(mrb)
            .map_err(|_| CodecError::Malformed)?;
        let args = RArray::from_value(args).ok_or(CodecError::Malformed)?;
        let kwargs = RHash::from_value(kwargs).ok_or(CodecError::Malformed)?;
        let mut symbol_keys = true;
        kwargs.foreach(mrb, |key: Value, _: Value| {
            symbol_keys = Symbol::from_value(key).is_some();
            Ok(if symbol_keys {
                ForEach::Continue
            } else {
                ForEach::Stop
            })
        })?;
        if !symbol_keys {
            return Err(CodecError::Malformed);
        }
        Ok(Arguments {
            args: args.iter(mrb).collect(),
            // An empty keyword map stays absent so an entrypoint taking only
            // positionals never sees a trailing Hash it did not ask for.
            kwargs: (!kwargs.is_empty()).then_some(kwargs),
        })
    }

    fn encode_value(
        kobako: &Kobako,
        value: Value,
        message: Vec<u8>,
    ) -> Result<Vec<u8>, CodecError> {
        kobako.encode_value(value, message)
    }

    fn decode_reply_value(kobako: &Kobako, bytes: &[u8]) -> Result<Value, CodecError> {
        read_value(kobako, bytes)
    }

    fn decode_yield_arguments(kobako: &Kobako, bytes: &[u8]) -> Result<Vec<Value>, CodecError> {
        let error = ErrorCell::default();
        let elements = ElementsVisitor(MrbVisitor::new(kobako, &error));
        read_sole(bytes, elements).map_err(|_| error.into_codec_error())
    }
}

fn read_value(kobako: &Kobako, bytes: &[u8]) -> Result<Value, CodecError> {
    let error = ErrorCell::default();
    read_sole(bytes, MrbVisitor::new(kobako, &error)).map_err(|_| error.into_codec_error())
}

/// Read a payload's one value as `visitor` makes it, refusing any bytes
/// after it.
fn read_sole<V: Visitor>(bytes: &[u8], visitor: V) -> Result<V::Value, Error> {
    let mut decoder = Decoder::new(bytes);
    let value = decoder.read(visitor)?;
    decoder.end()?;
    Ok(value)
}
