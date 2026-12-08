//! Reading and keeping an object's instance variables: those a script may
//! read, through beni's typed wrapper, and Net::HTTP's hidden ones, under a
//! name lacking `@`, which no script reads or lists.

use beni::prelude::*;
use beni::sys::{self, AsRawId, AsRawValue, FromRawValue};
use beni::value::qnil;
use beni::{Error, IntoId, Mrb, RObject, Value};

/// The instance variable `name` of `object`, or `nil` where it holds none,
/// as `mrb_iv_get` answers a value with no variable table.
pub(crate) fn ivar_get(mrb: &Mrb, object: Value, name: &core::ffi::CStr) -> Result<Value, Error> {
    match RObject::from_value(object) {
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
    match RObject::from_value(object) {
        Some(object) => object.ivar_set(mrb, name, value),
        None => Err(crate::errno::argument_error(
            mrb,
            "cannot set instance variable",
        )),
    }
}

/// The value `hidden_set` left on `object` under `name`, or `nil`.
pub(crate) fn hidden_get(mrb: &Mrb, object: Value, name: &core::ffi::CStr) -> Result<Value, Error> {
    let id = name.into_id(mrb)?.as_raw();
    // SAFETY: `mrb` is live, and `object` and `id` came from it;
    // `mrb_iv_get` raises nothing, answering `nil` for an object without one.
    Ok(unsafe { Value::from_raw(sys::mrb_iv_get(mrb.as_ptr(), object.as_raw(), id)) })
}

/// Leave `value` on `object` under `name`, which lacks the `@` beni's
/// `ivar_set` asks for. A frozen `object` raises `FrozenError`.
pub(crate) fn hidden_set(
    mrb: &Mrb,
    object: Value,
    name: &core::ffi::CStr,
    value: Value,
) -> Result<(), Error> {
    let id = name.into_id(mrb)?.as_raw();
    sys::protect(mrb, |mrb| {
        // SAFETY: `mrb` is live, and `object`, `id`, and `value` came from
        // it; a raise leaves through `protect`, holding nothing to drop.
        unsafe { sys::mrb_iv_set(mrb.as_ptr(), object.as_raw(), id, value.as_raw()) };
        qnil().as_value()
    })?;
    Ok(())
}
