//! Reading and keeping an object's instance variables through beni's typed
//! wrapper: a plain object's, under a name a script could write, and a data
//! carrier's under any name, a hidden one lacking `@` included, which no
//! script reads or lists.

use beni::prelude::*;
use beni::value::qnil;
use beni::{Error, Mrb, RObject, RTypedData, Value};

/// The instance variable `name` of `object`, or `nil` where it holds none,
/// as `mrb_iv_get` answers a value with no variable table.
pub(crate) fn ivar_get(mrb: &Mrb, object: Value, name: &core::ffi::CStr) -> Result<Value, Error> {
    if let Some(object) = RObject::from_value(object) {
        return object.ivar_get(mrb, name);
    }
    match RTypedData::from_value(object) {
        Some(object) => object.ivar_get(mrb, name),
        None => Ok(qnil().as_value()),
    }
}

/// Set the instance variable `name` of `object` to `value`. A frozen
/// `object` raises `FrozenError`, and a value with no variable table
/// `ArgumentError`.
pub(crate) fn ivar_set(
    mrb: &Mrb,
    object: Value,
    name: &core::ffi::CStr,
    value: Value,
) -> Result<(), Error> {
    if let Some(object) = RObject::from_value(object) {
        return object.ivar_set(mrb, name, value);
    }
    match RTypedData::from_value(object) {
        Some(object) => object.ivar_set(mrb, name, value),
        None => Err(crate::errno::argument_error(
            mrb,
            "cannot set instance variable",
        )),
    }
}
