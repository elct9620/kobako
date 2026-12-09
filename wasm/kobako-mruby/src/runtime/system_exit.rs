//! `SystemExit#status` and `#success?`, which CRuby defines and mruby
//! 4.0's `mruby-exit` leaves out.
//!
//! `exit` keeps its status where only `Exception::exit_status` reads it; a
//! `SystemExit` raised by hand carries none and answers 0, as CRuby's
//! `SystemExit.new` does.

use beni::convert::FromValue;
use beni::{Error, Exception, IntoValue, Mrb, Value};

/// The status a `SystemExit` ends a process with.
pub(crate) fn status_of(mrb: &Mrb, exc: Exception) -> Result<i32, Error> {
    match exc.is_exit() {
        true => exc.exit_status(mrb),
        false => Ok(0),
    }
}

fn status(mrb: &Mrb, self_: Value) -> Result<i32, Error> {
    Exception::from_value(self_).map_or(Ok(0), |exc| status_of(mrb, exc))
}

pub(super) fn system_exit_status(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(i64::from(status(mrb, self_)?).into_value(mrb))
}

pub(super) fn system_exit_success_p(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok((status(mrb, self_)? == 0).into_value(mrb))
}
