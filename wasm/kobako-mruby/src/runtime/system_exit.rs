//! `SystemExit#status` and `#success?`, which CRuby defines and mruby
//! 4.0's `mruby-exit` leaves out, and `Kernel#exit!` as CRuby's.
//!
//! `exit` keeps its status where only `Exception::exit_status` reads it; a
//! `SystemExit` raised by hand carries none and answers 0, as CRuby's
//! `SystemExit.new` does.

use beni::convert::FromValue;
use beni::scan_args::scan_args;
use beni::{Error, Exception, IntoValue, Mrb, Qfalse, Qtrue, TryConvert, Value};

/// The status a `SystemExit` ends a process with.
pub(crate) fn status_of(mrb: &Mrb, exc: Exception) -> Result<i32, Error> {
    match exc.is_exit() {
        true => exc.exit_status(mrb),
        false => Ok(0),
    }
}

/// The status a process ending with `status` reports, as Linux's
/// `exit_group` keeps only its low byte.
pub(crate) fn reported(status: i32) -> i32 {
    status & 0xff
}

/// `exit!(status = false)`: end the process at once, running no `ensure`,
/// as CRuby's does. `true` is 0, `false` 1, and an Integer past an `int`
/// raises `RangeError`, as `NUM2INT` refuses it.
pub(super) fn kernel_exit_bang(mrb: &Mrb, _self: Value, _args: &[Value]) -> Result<Value, Error> {
    let args = scan_args::<(), (Option<Value>,), (), (), (), ()>(mrb)?;
    let status = match args.optional.0 {
        None => 1,
        Some(status) if Qtrue::from_value(status).is_some() => 0,
        Some(status) if Qfalse::from_value(status).is_some() => 1,
        Some(status) => i32::try_convert(status, mrb)?,
    };
    std::process::exit(reported(status))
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
