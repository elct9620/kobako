//! `SystemExit.new(status)`, `#status`, and `#success?`, which CRuby
//! defines and mruby 4.0's `mruby-exit` leaves out, and `Kernel#exit` and
//! `#exit!` as CRuby's.
//!
//! A `SystemExit` keeps its status as `@status`, as mruby 4.1's `exit`
//! does; one mruby's own `exit` raised keeps it where only
//! `Exception::exit_status` reads it.

use beni::convert::FromValue;
use beni::scan_args::scan_args;
use beni::{
    Error, Exception, ExceptionClass, Integer, IntoValue, Mrb, Object, Qfalse, Qtrue, RString,
    ReprValue, TryConvert, Value,
};

/// The status a `SystemExit` ends a process with, 0 for one carrying none.
pub(crate) fn status_of(mrb: &Mrb, exc: Exception) -> Result<i32, Error> {
    if exc.is_exit() {
        return exc.exit_status(mrb);
    }
    let held = exc.ivar_get::<_, Value>(mrb, c"@status")?;
    Integer::from_value(held).map_or(Ok(0), |status| i32::try_convert(status.as_value(), mrb))
}

/// The status `status` names, as CRuby's `exit_status_code` reads one:
/// `true` is 0, `false` 1, and an Integer past an `int` raises
/// `RangeError`, as `NUM2INT` refuses it.
fn status_named(mrb: &Mrb, status: Value) -> Result<i32, Error> {
    match () {
        _ if Qtrue::from_value(status).is_some() => Ok(0),
        _ if Qfalse::from_value(status).is_some() => Ok(1),
        _ => i32::try_convert(status, mrb),
    }
}

/// A `SystemExit` of `class` ending with `status` and saying `message`.
fn system_exit(
    mrb: &Mrb,
    class: ExceptionClass,
    status: i32,
    message: RString,
) -> Result<Value, Error> {
    let exc = class.new_str(mrb, message);
    exc.ivar_set(mrb, c"@status", i64::from(status))?;
    Ok(exc.as_value())
}

/// `SystemExit.new(status = true, message = "SystemExit")`: a leading
/// `true`, `false`, or Integer is the status, as CRuby's `exit_initialize`
/// takes it.
pub(super) fn system_exit_new(mrb: &Mrb, self_: Value, _args: &[Value]) -> Result<Value, Error> {
    let args = scan_args::<(), (Option<Value>, Option<Value>), (), (), (), ()>(mrb)?;
    let class = ExceptionClass::try_convert(self_, mrb)?;
    let (status, message) = match args.optional {
        (Some(status), message)
            if Integer::from_value(status).is_some()
                || Qtrue::from_value(status).is_some()
                || Qfalse::from_value(status).is_some() =>
        {
            (status_named(mrb, status)?, message)
        }
        (message, _) => (0, message),
    };
    let message = match message {
        Some(message) => message.funcall::<_, _, RString>(mrb, c"to_s", ())?,
        None => class
            .as_value()
            .funcall::<_, _, RString>(mrb, c"to_s", ())?,
    };
    system_exit(mrb, class, status, message)
}

/// `exit(status = true)`: raise a `SystemExit` ending with the status, as
/// CRuby's does, an Integer past an `int` raising `RangeError` first.
pub(super) fn kernel_exit(mrb: &Mrb, _self: Value, _args: &[Value]) -> Result<Value, Error> {
    let args = scan_args::<(), (Option<Value>,), (), (), (), ()>(mrb)?;
    let status = args
        .optional
        .0
        .map_or(Ok(0), |status| status_named(mrb, status))?;
    let class = mrb.exc_get(c"SystemExit")?;
    let exc = system_exit(mrb, class, status, mrb.str_new_static(b"exit"))?;
    Err(Error::Exception(exc))
}

/// The status a process ending with `status` reports, as Linux's
/// `exit_group` keeps only its low byte.
pub(crate) fn reported(status: i32) -> i32 {
    status & 0xff
}

/// `exit!(status = false)`: end the process at once, running no `ensure`,
/// as CRuby's does.
pub(super) fn kernel_exit_bang(mrb: &Mrb, _self: Value, _args: &[Value]) -> Result<Value, Error> {
    let args = scan_args::<(), (Option<Value>,), (), (), (), ()>(mrb)?;
    let status = args
        .optional
        .0
        .map_or(Ok(1), |status| status_named(mrb, status))?;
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
