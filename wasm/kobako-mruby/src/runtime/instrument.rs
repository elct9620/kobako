//! `Kobako.instrument`: a guest marks a span of its own, as ActiveSupport's
//! `instrument(name, payload = {}) { |payload| }` does.
//!
//! The block form alone closes every span it opens. The payload is yielded
//! to the block and sent with the exit, so what the block adds reaches the
//! record. The guest never learns whether its run is recorded: a host that
//! serves no spans and a run left out of the sample both run the block the
//! same way.

use beni::prelude::*;
use beni::{Error, Mrb, Proc, RHash, Symbol, Value};
use kobako_core::{enter_span, exit_span};
use kobako_transport::envelope::{span, FieldValue, SpanExit};

/// A payload value as the exit carries it, owned until the exit is built.
enum ExitValue {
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
    let label: String = name.funcall(mrb, c"to_s", ())?;
    let payload = payload.unwrap_or_else(|| mrb.hash_new());
    for key in payload.keys(mrb).entries(mrb) {
        let key = key_name_of(mrb, key)?;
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
        Err(Error::Exception(raised)) if raised.as_break().is_none() => Some((
            raised.classname(mrb),
            Error::Exception(*raised).message(mrb),
        )),
        _ => None,
    };
    // A payload that cannot be read still closes the span, and what the
    // block did stands either way.
    let fields = fields_of(mrb, payload).unwrap_or_default();
    exit_span(SpanExit {
        id,
        exception: exception
            .as_ref()
            .map(|(class, message)| (class.as_str(), message.as_str())),
        fields: fields
            .iter()
            .map(|(key, value)| (key.as_str(), field_value_of(value)))
            .collect(),
    });
    ran
}

/// A payload key as the exit names it: a Symbol by its name, anything
/// else by its `to_s`.
fn key_name_of(mrb: &Mrb, key: Value) -> Result<String, Error> {
    match Symbol::from_value(key) {
        Some(symbol) => symbol.name(mrb),
        None => key.funcall(mrb, c"to_s", ()),
    }
}

/// The payload's pairs in order, each value as the exit carries it.
fn fields_of(mrb: &Mrb, payload: RHash) -> Result<Vec<(String, ExitValue)>, Error> {
    let keys = payload.keys(mrb).entries(mrb).collect::<Vec<_>>();
    keys.into_iter()
        .map(|key| {
            let value: Value = payload.aref(mrb, key)?;
            Ok((key_name_of(mrb, key)?, exit_value_of(mrb, value)?))
        })
        .collect()
}

/// `value` as the exit carries it. A Symbol travels as its name; a value
/// the wire has no kind for travels as its `inspect`, so the record still
/// says what it was.
fn exit_value_of(mrb: &Mrb, value: Value) -> Result<ExitValue, Error> {
    if let Some(int) = i64::from_value(value) {
        return Ok(ExitValue::Integer(int));
    }
    if let Some(float) = f64::from_value(value) {
        return Ok(ExitValue::Float(float));
    }
    Ok(match value.classname(mrb).as_str() {
        "NilClass" => ExitValue::Nil,
        "TrueClass" => ExitValue::Bool(true),
        "FalseClass" => ExitValue::Bool(false),
        "String" => ExitValue::Text(value.funcall(mrb, c"to_s", ())?),
        "Symbol" => ExitValue::Text(key_name_of(mrb, value)?),
        _ => ExitValue::Text(value.funcall(mrb, c"inspect", ())?),
    })
}

fn field_value_of(value: &ExitValue) -> FieldValue<'_> {
    match value {
        ExitValue::Nil => FieldValue::Nil,
        ExitValue::Bool(flag) => FieldValue::Bool(*flag),
        ExitValue::Integer(int) => FieldValue::Integer(*int),
        ExitValue::Float(float) => FieldValue::float(*float),
        ExitValue::Text(text) => FieldValue::Text(text),
    }
}
