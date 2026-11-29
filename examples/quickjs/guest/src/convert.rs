//! JavaScript values to and from the MessagePack values the wire carries.
//!
//! The mapping follows what a Ruby-to-JavaScript bridge such as mini_racer
//! does: a Ruby Symbol and a Hash key arrive as JavaScript strings, and a
//! JavaScript number with no fractional part leaves as an Integer. A
//! Handle crosses as the proxy the prelude builds for it, and reads back
//! as the same id.

use kobako_codec::msgpack::codec::MAX_NESTING_DEPTH;
use kobako_codec::msgpack::Value;
use rquickjs::{
    Array, ArrayBuffer, BigInt, Ctx, Exception, Function, Object, Result, String as JsString,
    Symbol, TypedArray, Value as JsValue,
};

/// Integers past this magnitude lose precision as a JavaScript number, so
/// they cross as a BigInt instead.
const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

/// What a conversion needs from the prelude: the key a Handle proxy answers
/// its id under, and the factory that builds one.
pub(crate) struct Bridge<'js> {
    pub(crate) handle_key: Symbol<'js>,
    pub(crate) handle: Function<'js>,
}

impl<'js> Bridge<'js> {
    /// A JavaScript value as the wire carries it. A value with no wire form,
    /// such as a function, throws a `TypeError` the script can catch.
    pub(crate) fn to_wire(&self, ctx: &Ctx<'js>, value: &JsValue<'js>) -> Result<Value> {
        self.to_wire_at(ctx, value, 0)
    }

    fn to_wire_at(&self, ctx: &Ctx<'js>, value: &JsValue<'js>, depth: usize) -> Result<Value> {
        if depth > MAX_NESTING_DEPTH {
            return Err(Exception::throw_range(
                ctx,
                "value nests too deeply to cross to the host",
            ));
        }
        if value.is_undefined() || value.is_null() {
            return Ok(Value::Nil);
        }
        if let Some(flag) = value.as_bool() {
            return Ok(Value::Bool(flag));
        }
        if let Some(int) = value.as_int() {
            return Ok(Value::Int(int.into()));
        }
        if let Some(float) = value.as_float() {
            return Ok(number(float));
        }
        if let Some(text) = value.as_string() {
            return Ok(Value::Str(text.to_string()?));
        }
        if let Some(big) = value.as_big_int() {
            return Ok(Value::Int(big.clone().to_i64()?));
        }
        if let Some(symbol) = value.as_symbol() {
            let name: Option<String> = symbol.description()?.get()?;
            return Ok(Value::Sym(name.unwrap_or_default()));
        }
        if value.is_function() {
            return Err(Exception::throw_type(
                ctx,
                "a function cannot cross to the host",
            ));
        }
        let Some(object) = value.as_object() else {
            let kind = value.type_name();
            return Err(Exception::throw_type(
                ctx,
                &format!("a {kind} cannot cross to the host"),
            ));
        };
        let id: JsValue = object.get(self.handle_key.clone())?;
        if let Some(id) = id.as_number() {
            return Ok(Value::Handle(id as u32));
        }
        if let Some(bytes) = bytes_of(value) {
            return Ok(Value::Bin(bytes));
        }
        if let Some(array) = object.as_array() {
            let items = array
                .iter::<JsValue>()
                .map(|item| self.to_wire_at(ctx, &item?, depth + 1))
                .collect::<Result<_>>()?;
            return Ok(Value::Array(items));
        }
        let mut pairs = Vec::new();
        for entry in object.props::<String, JsValue>() {
            let (key, item) = entry?;
            pairs.push((Value::Str(key), self.to_wire_at(ctx, &item, depth + 1)?));
        }
        Ok(Value::Map(pairs))
    }

    /// A wire value as JavaScript sees it.
    pub(crate) fn to_js(&self, ctx: &Ctx<'js>, value: Value) -> Result<JsValue<'js>> {
        Ok(match value {
            Value::Nil => JsValue::new_null(ctx.clone()),
            Value::Bool(flag) => JsValue::new_bool(ctx.clone(), flag),
            Value::Int(int) => integer(ctx, int)?,
            Value::UInt(int) => match i64::try_from(int) {
                Ok(int) => integer(ctx, int)?,
                Err(_) => JsValue::new_float(ctx.clone(), int as f64),
            },
            Value::Float(float) => JsValue::new_float(ctx.clone(), float),
            Value::Str(text) | Value::Sym(text) => {
                JsString::from_str(ctx.clone(), &text)?.into_value()
            }
            Value::Bin(bytes) => TypedArray::<u8>::new(ctx.clone(), bytes)?.into_value(),
            Value::Array(items) => {
                let array = Array::new(ctx.clone())?;
                for (index, item) in items.into_iter().enumerate() {
                    array.set(index, self.to_js(ctx, item)?)?;
                }
                array.into_value()
            }
            Value::Map(pairs) => {
                let object = Object::new(ctx.clone())?;
                for (key, item) in pairs {
                    object.set(key_text(ctx, key)?, self.to_js(ctx, item)?)?;
                }
                object.into_value()
            }
            Value::Handle(id) => self.handle.call((id,))?,
        })
    }
}

/// A JavaScript number has no integer type of its own, so one with no
/// fractional part that a double holds exactly crosses as an Integer.
fn number(float: f64) -> Value {
    if float.fract() == 0.0 && float.abs() <= MAX_SAFE_INTEGER as f64 {
        Value::Int(float as i64)
    } else {
        Value::Float(float)
    }
}

fn integer<'js>(ctx: &Ctx<'js>, int: i64) -> Result<JsValue<'js>> {
    if (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&int) {
        Ok(JsValue::new_number(ctx.clone(), int as f64))
    } else {
        Ok(BigInt::from_i64(ctx.clone(), int)?.into_value())
    }
}

/// The bytes of a Uint8Array or an ArrayBuffer.
pub(crate) fn bytes_of(value: &JsValue<'_>) -> Option<Vec<u8>> {
    if let Ok(array) = TypedArray::<u8>::from_value(value.clone()) {
        // SAFETY: the slice is copied before any JavaScript runs again.
        return unsafe { array.as_bytes() }.map(<[u8]>::to_vec);
    }
    let buffer = ArrayBuffer::from_value(value.clone())?;
    // SAFETY: as above.
    unsafe { buffer.as_bytes() }.map(<[u8]>::to_vec)
}

/// An object key: JavaScript keys are strings, so a Ruby Symbol or Integer
/// key reads as its name.
fn key_text(ctx: &Ctx<'_>, key: Value) -> Result<String> {
    match key {
        Value::Str(text) | Value::Sym(text) => Ok(text),
        Value::Int(int) => Ok(int.to_string()),
        Value::UInt(int) => Ok(int.to_string()),
        _ => Err(Exception::throw_type(
            ctx,
            "a Hash key must be a String, Symbol, or Integer",
        )),
    }
}
