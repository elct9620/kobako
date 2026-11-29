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
use kobako_transport::envelope::{Field, SpanExit};

/// The keys kobako writes itself, refused so a guest cannot pass for it.
const RESERVED: [&str; 3] = ["label", "exception", "forced"];

/// The prefix kobako's own names stand under.
const RESERVED_PREFIX: &str = "kobako.";

/// A payload value as the exit carries it, owned until the exit is built.
enum Owned {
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
        let key = key_name(mrb, key)?;
        if reserved(&key) {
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
    let fields = fields_of(mrb, payload)?;
    exit_span(SpanExit {
        id,
        exception: exception
            .as_ref()
            .map(|(class, message)| (class.as_str(), message.as_str())),
        fields: fields
            .iter()
            .map(|(key, value)| (key.as_str(), field_of(value)))
            .collect(),
    });
    ran
}

fn reserved(key: &str) -> bool {
    RESERVED.contains(&key) || key.starts_with(RESERVED_PREFIX)
}

/// A payload key as the exit names it: a Symbol by its name, anything
/// else by its `to_s`.
fn key_name(mrb: &Mrb, key: Value) -> Result<String, Error> {
    match Symbol::from_value(key) {
        Some(symbol) => symbol.name(mrb),
        None => key.funcall(mrb, c"to_s", ()),
    }
}

/// The payload's pairs in order, each value as the exit carries it.
fn fields_of(mrb: &Mrb, payload: RHash) -> Result<Vec<(String, Owned)>, Error> {
    let keys = payload.keys(mrb).entries(mrb).collect::<Vec<_>>();
    keys.into_iter()
        .map(|key| {
            let value: Value = payload.aref(mrb, key)?;
            Ok((key_name(mrb, key)?, owned_of(mrb, value)?))
        })
        .collect()
}

/// `value` as the exit carries it. A Symbol travels as its name; a value
/// the wire has no kind for travels as its `inspect`, so the record still
/// says what it was.
fn owned_of(mrb: &Mrb, value: Value) -> Result<Owned, Error> {
    if let Some(int) = i64::from_value(value) {
        return Ok(Owned::Integer(int));
    }
    if let Some(float) = f64::from_value(value) {
        return Ok(Owned::Float(float));
    }
    Ok(match value.classname(mrb).as_str() {
        "NilClass" => Owned::Nil,
        "TrueClass" => Owned::Bool(true),
        "FalseClass" => Owned::Bool(false),
        "String" => Owned::Text(value.funcall(mrb, c"to_s", ())?),
        "Symbol" => Owned::Text(key_name(mrb, value)?),
        _ => Owned::Text(value.funcall(mrb, c"inspect", ())?),
    })
}

fn field_of(value: &Owned) -> Field<'_> {
    match value {
        Owned::Nil => Field::Nil,
        Owned::Bool(flag) => Field::Bool(*flag),
        Owned::Integer(int) => Field::Integer(*int),
        Owned::Float(float) => Field::float(*float),
        Owned::Text(text) => Field::Text(text),
    }
}
