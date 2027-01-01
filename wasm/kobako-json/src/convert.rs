//! `serde_json::Value` ⇄ mruby `Value` bridge for the JSON surface.
//!
//! `decode` (inbound, used by `parse`) maps parsed JSON to native mruby
//! values; `encode` (outbound, used by `generate` / `pretty_generate`)
//! maps mruby values to JSON. Both honor one nesting bound owned by this
//! capability.
//!
//! The outbound walk classifies a value by its native mruby type, not its
//! Ruby class identity, and reaches a non-native object ONLY through the
//! `Object`-rooted `as_json` hook. Keying on the type tag means a subclass
//! of a native type still serializes as that kind, while a capability proxy
//! — whatever names it answers to — cannot masquerade as one. It
//! never probes a value via `respond_to?` or a conversion protocol
//! (`to_ary` / `to_hash` / a bare `to_json`): on a capability proxy those
//! forward to the host — `respond_to?` lies (the proxy answers every name)
//! and an undefined convert method fires `method_missing`. A method
//! *defined* on `Object` never reaches `method_missing`, so the hook
//! refuses a `Kobako::Handle` / a bound constant / un-opted object without a host
//! round-trip.

use crate::errors::{generator_error, key_added_error, parser_error};
use beni::prelude::*;
use beni::value::qnil;
use beni::{
    Error, Float, ForEach, Integer, IntoValue, Mrb, Qfalse, Qtrue, RArray, RHash, RString, Symbol,
    Value,
};
use serde_json::{Map, Number, Value as JsonValue};

/// The maximum container nesting `generate` accepts. serde_json's parse
/// recursion limit (128) admits 127 nested levels and rejects the 128th;
/// the outbound walk mirrors that exact bound so a generated structure
/// always re-parses — a value one path rejects the other rejects too.
const MAX_NESTING_DEPTH: usize = 127;

pub(crate) fn decode(mrb: &Mrb, json: &JsonValue, symbolize: bool) -> Result<Value, Error> {
    match json {
        JsonValue::Null => Ok(qnil().as_value()),
        JsonValue::Bool(b) => Ok(b.into_value(mrb)),
        JsonValue::Number(n) => decode_number(mrb, n),
        JsonValue::String(s) => Ok(mrb.str_new(s.as_bytes())?.as_value()),
        JsonValue::Array(items) => {
            let ary = mrb.ary_new();
            for item in items {
                ary.push(mrb, decode(mrb, item, symbolize)?)?;
            }
            Ok(ary.as_value())
        }
        JsonValue::Object(map) => {
            let hash = mrb.hash_new();
            for (k, v) in map {
                let key = decode_key(mrb, k, symbolize)?;
                hash.aset(mrb, key, decode(mrb, v, symbolize)?)?;
            }
            Ok(hash.as_value())
        }
    }
}

/// An integer of any length reads as that exact Integer, as in CRuby.
fn decode_number(mrb: &Mrb, n: &Number) -> Result<Value, Error> {
    // `arbitrary_precision` keeps the original literal, so its textual
    // form distinguishes an integer from a real even past `u64` range.
    let literal = n.to_string();
    if literal.contains(['.', 'e', 'E']) {
        let f = n
            .as_f64()
            .ok_or_else(|| parser_error(mrb, "number is out of range"))?;
        return Ok(f.into_value(mrb));
    }
    if let Ok(value) = literal.parse::<i64>() {
        return Ok(value.into_value(mrb));
    }
    if let Ok(value) = literal.parse::<i128>() {
        return Ok(value.into_value(mrb));
    }
    if let Ok(value) = literal.parse::<u128>() {
        return Ok(value.into_value(mrb));
    }
    // beni builds no Integer wider than 128 bits from text, so the
    // interpreter reads the digits serde has already validated.
    mrb.str_new(literal.as_bytes())?
        .as_value()
        .funcall(mrb, c"to_i", ())
}

/// Interning routes through `String#to_sym` rather than a `CStr`, so a key
/// carrying a NUL interns intact.
fn decode_key(mrb: &Mrb, key: &str, symbolize: bool) -> Result<Value, Error> {
    let s = mrb.str_new(key.as_bytes())?.as_value();
    if symbolize {
        s.funcall(mrb, c"to_sym", ())
    } else {
        Ok(s)
    }
}

pub(crate) fn encode(mrb: &Mrb, val: Value, depth: usize) -> Result<JsonValue, Error> {
    // Dispatch on the value's native mruby type through the safe `FromValue`
    // downcast / tag predicates — never on its Ruby class identity, so a
    // native subclass still serializes as its kind and a capability proxy
    // cannot masquerade by answering a name.
    if let Some(int) = Integer::from_value(val) {
        return number_from_integer(mrb, int);
    }
    if let Some(f) = Float::from_value(val) {
        return number_from_f64(mrb, f.to_f64());
    }
    if val.is_nil() {
        return Ok(JsonValue::Null);
    }
    if Qtrue::from_value(val).is_some() {
        return Ok(JsonValue::Bool(true));
    }
    if Qfalse::from_value(val).is_some() {
        return Ok(JsonValue::Bool(false));
    }
    if let Some(s) = RString::from_value(val) {
        return Ok(JsonValue::String(utf8_string(mrb, s)?));
    }
    if let Some(symbol) = Symbol::from_value(val) {
        return Ok(JsonValue::String(utf8_symbol_name(mrb, symbol)?));
    }
    if let Some(ary) = RArray::from_value(val) {
        return encode_array(mrb, ary, depth);
    }
    if let Some(hash) = RHash::from_value(val) {
        return encode_hash(mrb, hash, depth);
    }
    // Any other value — including a `Kobako::Handle` or a bound constant — is reached
    // only through the `Object`-rooted `as_json` hook.
    encode_via_as_json(mrb, val, depth)
}

/// An Integer of any width is written as its exact digits, as in CRuby.
fn number_from_integer(mrb: &Mrb, int: Integer) -> Result<JsonValue, Error> {
    if let Ok(n) = int.to_i64(mrb) {
        return Ok(JsonValue::Number(Number::from(n)));
    }
    integer_digits(mrb, int)?
        .parse::<Number>()
        .map(JsonValue::Number)
        .map_err(|_| generator_error(mrb, "integer is not a valid JSON number"))
}

/// The digits come from mruby's own render, not a `to_s` the guest could
/// redefine.
fn integer_digits(mrb: &Mrb, int: Integer) -> Result<String, Error> {
    int.to_r_string_radix(mrb, 10)?.to_string(mrb)
}

fn number_from_f64(mrb: &Mrb, f: f64) -> Result<JsonValue, Error> {
    Number::from_f64(f)
        .map(JsonValue::Number)
        .ok_or_else(|| generator_error(mrb, "NaN and Infinity are not valid JSON"))
}

fn encode_array(mrb: &Mrb, ary: RArray, depth: usize) -> Result<JsonValue, Error> {
    if depth >= MAX_NESTING_DEPTH {
        return Err(too_deep(mrb));
    }
    // A value's opt-in hook may change the Array mid-walk, so its length is
    // asked at each step, as CRuby's `generate_json_array` asks it.
    let mut items = Vec::with_capacity(ary.len());
    while items.len() < ary.len() {
        let elem: Value = ary.entry(mrb, items.len().cast_signed())?;
        items.push(encode(mrb, elem, depth + 1)?);
    }
    Ok(JsonValue::Array(items))
}

fn encode_hash(mrb: &Mrb, hash: RHash, depth: usize) -> Result<JsonValue, Error> {
    if depth >= MAX_NESTING_DEPTH {
        return Err(too_deep(mrb));
    }
    // A value's opt-in hook is guest code running mid-walk, so the walk reads
    // a snapshot of the keys rather than the live table, whose walk ends in
    // an error once a hook changes the pair count. A key the hook removed is
    // skipped and one it added is refused, as in CRuby.
    let size = hash.len();
    let keys = hash.keys(mrb)?;
    let mut map = Map::with_capacity(size);
    for key in keys.iter(mrb) {
        // A key with no JSON form is refused before it is looked up, since one
        // changed after it was stored is found no more.
        let name = encode_key(mrb, key)?;
        if !holds(mrb, hash, key)? {
            continue;
        }
        let value = value_at(mrb, hash, key)?;
        map.insert(name, encode(mrb, value, depth + 1)?);
        if hash.len() > size {
            return Err(key_added_error(mrb));
        }
    }
    // A hook that removed one key and added another leaves the pair count
    // unchanged, so the addition shows only as more pairs than the snapshot
    // keys still present.
    let mut key_count = 0;
    for key in keys.iter(mrb) {
        key_count += usize::from(holds(mrb, hash, key)?);
    }
    if hash.len() > key_count {
        return Err(key_added_error(mrb));
    }
    Ok(JsonValue::Object(map))
}

/// Whether `hash` still holds `key`, by the C lookup and not a Ruby `[]`
/// dispatch; a key whose own `hash` raises still reads as present.
fn holds(mrb: &Mrb, hash: RHash, key: Value) -> Result<bool, Error> {
    if is_nan(key) {
        return Ok(nan_value(mrb, hash)?.is_some());
    }
    Ok(hash.has_key(mrb, key).unwrap_or(true))
}

/// What `hash` holds at `key`, as `holds` finds it.
fn value_at(mrb: &Mrb, hash: RHash, key: Value) -> Result<Value, Error> {
    let value = if is_nan(key) {
        nan_value(mrb, hash)?
    } else {
        hash.aref(mrb, key).ok()
    };
    Ok(value.unwrap_or(qnil().as_value()))
}

/// NaN equals nothing, itself included, so no lookup finds one.
fn is_nan(key: Value) -> bool {
    Float::from_value(key).is_some_and(|float| float.to_f64().is_nan())
}

/// The value of the last pair a NaN keys, as the last member of one name is
/// the one kept; `None` when there is none.
fn nan_value(mrb: &Mrb, hash: RHash) -> Result<Option<Value>, Error> {
    let mut result = None;
    hash.foreach(mrb, |key: Value, value: Value| {
        if is_nan(key) {
            result = Some(value);
        }
        Ok(ForEach::Continue)
    })?;
    Ok(result)
}

/// A `String`, `Symbol`, or JSON-native scalar renders to text, as in CRuby;
/// any other key is refused rather than stringified through a
/// host-dispatching `to_s`. The `as_json` opt-in applies to values, never
/// to keys.
fn encode_key(mrb: &Mrb, key: Value) -> Result<String, Error> {
    if let Some(int) = Integer::from_value(key) {
        return integer_digits(mrb, int);
    }
    if Float::from_value(key).is_some() {
        return Ok(key.to_string(mrb));
    }
    if key.is_nil() {
        return Ok(String::new());
    }
    if Qtrue::from_value(key).is_some() {
        return Ok("true".to_string());
    }
    if Qfalse::from_value(key).is_some() {
        return Ok("false".to_string());
    }
    if let Some(s) = RString::from_value(key) {
        return utf8_string(mrb, s);
    }
    if let Some(symbol) = Symbol::from_value(key) {
        return utf8_symbol_name(mrb, symbol);
    }
    Err(generator_error(
        mrb,
        &format!("{} is not a valid JSON object key", key.classname(mrb)),
    ))
}

fn encode_via_as_json(mrb: &Mrb, val: Value, depth: usize) -> Result<JsonValue, Error> {
    if depth >= MAX_NESTING_DEPTH {
        return Err(too_deep(mrb));
    }
    // The `Object#as_json` default raises `JSON::GeneratorError`; only an
    // object that overrode it returns a value to encode. The raise
    // resolves on `Object`, never `method_missing`, so a proxy refuses
    // here without forwarding to the host.
    let projected = val.funcall(mrb, c"as_json", ())?;
    encode(mrb, projected, depth + 1)
}

/// JSON text is UTF-8, so a non-UTF-8 byte sequence is refused rather than
/// lossily transcoded.
fn utf8_string(mrb: &Mrb, s: RString) -> Result<String, Error> {
    // SAFETY: the bytes are copied out before any other mruby call.
    let bytes = unsafe { s.as_slice(mrb) }.to_vec();
    String::from_utf8(bytes).map_err(|_| generator_error(mrb, "string is not valid UTF-8"))
}

/// Held to `utf8_string`'s rule, so a non-UTF-8 name is refused rather than
/// rendered into a different name.
fn utf8_symbol_name(mrb: &Mrb, symbol: Symbol) -> Result<String, Error> {
    symbol
        .name_bytes(mrb)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| generator_error(mrb, "symbol name is not valid UTF-8"))
}

fn too_deep(mrb: &Mrb) -> Error {
    generator_error(mrb, "nesting is too deep")
}
