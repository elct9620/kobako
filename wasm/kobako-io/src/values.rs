//! Reading and keeping mruby values where beni's typed wrapper stops: an
//! instance variable under a name lacking `@`, which no script reads or
//! lists, as mruby keeps a class's `__classname__`, and an Array's elements
//! as they are.

use beni::prelude::*;
use beni::sys::{self, AsRawId, AsRawValue, FromRawValue};
use beni::value::qnil;
use beni::{Error, IntoId, Mrb, RArray, Value};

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

/// An Array's elements as they are, which `RArray::to_vec` cannot read.
pub(crate) trait ToValues {
    fn to_values(self, mrb: &Mrb) -> Result<Vec<Value>, Error>;
}

impl ToValues for RArray {
    fn to_values(self, mrb: &Mrb) -> Result<Vec<Value>, Error> {
        (0..self.len())
            .map(|at| self.entry(mrb, at as isize))
            .collect()
    }
}
