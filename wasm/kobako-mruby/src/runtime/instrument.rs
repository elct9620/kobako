//! `Kobako.instrument`: a guest marks a span of its own, as ActiveSupport's
//! `instrument(name, payload = {}) { |payload| }` does.
//!
//! The block form alone closes every span it opens. The payload is yielded
//! to the block and sent with the exit, so what the block adds reaches the
//! trace. The guest never learns whether its run is recorded: a host that
//! serves no spans and a run left out of the sample both run the block the
//! same way.

use std::ffi::CStr;

use beni::prelude::*;
use beni::{Error, Float, Integer, Mrb, Proc, RHash, RString, Value};
use kobako_core::{enter_span, exit_span};
use kobako_transport::envelope::{span, FieldValue, SpanExit};

/// A field value the guest read, owned until the exit borrows it.
enum OwnedFieldValue {
    Nil,
    Bool(bool),
    Integer(i64),
    Float(f64),
    Text(String),
}

/// `Kobako.instrument(name, payload = {}) { |payload| ... }`, answering the
/// block's value and raising again whatever the block raised.
pub(crate) fn instrument(mrb: &Mrb, _self: Value, _args: &[Value]) -> Result<Value, Error> {
    let args =
        beni::scan_args::scan_args::<(Value,), (Option<RHash>,), (), (), (), Option<Proc>>(mrb)?;
    let (name,) = args.required;
    let (payload,) = args.optional;
    let Some(block) = args.block else {
        return Err(Error::new(
            mrb,
            mrb.exception_arg_error()?,
            "Kobako.instrument needs a block",
        ));
    };
    let label = text_of(mrb, name, c"to_s")?;
    let payload = payload.unwrap_or_else(|| mrb.hash_new());
    // A key that cannot be read names no field kobako writes; the exit leaves
    // it out and counts it.
    for key in payload.keys(mrb)?.entries(mrb) {
        let Ok(key) = key_name_of(mrb, key) else {
            continue;
        };
        if span::is_reserved(&key) {
            return Err(Error::new(
                mrb,
                mrb.exception_arg_error()?,
                &format!(
                    "Kobako.instrument payload cannot carry the key {key:?}, which kobako writes"
                ),
            ));
        }
    }

    let Some(id) = enter_span(&label) else {
        return block.call(mrb, (payload,));
    };
    let ran: Result<Value, Error> = block.call(mrb, (payload,));
    let exception = match &ran {
        Err(Error::Exception(error)) if error.as_break().is_none() => {
            Some((error.classname(mrb), Error::Exception(*error).message(mrb)))
        }
        _ => None,
    };
    // A field that cannot be read is left out and counted, as OpenTelemetry
    // keeps each attribute apart; the span closes and what the block did
    // stands either way.
    let (fields, dropped_fields) = fields_of(mrb, payload);
    exit_span(SpanExit {
        id,
        exception: exception
            .as_ref()
            .map(|(class, message)| (class.as_str(), message.as_str())),
        fields: fields
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_field_value()))
            .collect(),
        dropped_fields,
    });
    ran
}

/// A payload key as the exit names it: its `to_s`, which names a Symbol by
/// its name.
fn key_name_of(mrb: &Mrb, key: Value) -> Result<String, Error> {
    text_of(mrb, key, c"to_s")
}

/// What `method` answers of `value`, in UTF-8: a byte UTF-8 cannot spell is
/// replaced, as an exception's message is, so its text still reaches the
/// trace.
fn text_of(mrb: &Mrb, value: Value, method: &CStr) -> Result<String, Error> {
    let text: Value = value.funcall(mrb, method, ())?;
    match RString::from_value(text) {
        // SAFETY: the bytes are copied out before any other mruby call.
        Some(text) => Ok(String::from_utf8_lossy(unsafe { text.as_slice(mrb) }).into_owned()),
        None => Err(Error::new(
            mrb,
            mrb.exception_type_error()?,
            "a span's text is not a String",
        )),
    }
}

/// The payload's pairs in order, each value as the exit carries it, and how
/// many pairs it left out because reading one raised.
fn fields_of(mrb: &Mrb, payload: RHash) -> (Vec<(String, OwnedFieldValue)>, u32) {
    let Ok(keys) = payload.keys(mrb) else {
        return (Vec::new(), u32::try_from(payload.len()).unwrap_or(u32::MAX));
    };
    let keys = keys.entries(mrb).collect::<Vec<_>>();
    let mut dropped_fields = 0;
    let fields = keys
        .into_iter()
        .filter_map(|key| {
            let field = payload.aref(mrb, key).and_then(|value: Value| {
                Ok((
                    key_name_of(mrb, key)?,
                    OwnedFieldValue::from_value(mrb, value)?,
                ))
            });
            dropped_fields += u32::from(field.is_err());
            field.ok()
        })
        .collect();
    (fields, dropped_fields)
}

impl OwnedFieldValue {
    /// `value` as the exit carries it. A Symbol travels as its name; a value
    /// the wire has no kind for travels as its `inspect`, so the trace still
    /// says what it was.
    fn from_value(mrb: &Mrb, value: Value) -> Result<Self, Error> {
        if let Some(int) = Integer::from_value(value).and_then(|int| int.to_i64(mrb).ok()) {
            return Ok(Self::Integer(int));
        }
        if let Some(float) = Float::from_value(value) {
            return Ok(Self::Float(float.to_f64()));
        }
        Ok(match value.classname(mrb).as_str() {
            "NilClass" => Self::Nil,
            "TrueClass" => Self::Bool(true),
            "FalseClass" => Self::Bool(false),
            "String" | "Symbol" => Self::Text(text_of(mrb, value, c"to_s")?),
            _ => Self::Text(text_of(mrb, value, c"inspect")?),
        })
    }

    /// The field value an exit borrows from this one.
    fn as_field_value(&self) -> FieldValue<'_> {
        match self {
            Self::Nil => FieldValue::Nil,
            Self::Bool(flag) => FieldValue::Bool(*flag),
            Self::Integer(int) => FieldValue::Integer(*int),
            Self::Float(float) => FieldValue::float(*float),
            Self::Text(text) => FieldValue::Text(text),
        }
    }
}
