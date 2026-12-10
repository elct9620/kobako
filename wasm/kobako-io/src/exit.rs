//! `SystemExit.new(status)`, `#status`, and `#success?`, which CRuby
//! defines and mruby 4.0's `mruby-exit` leaves out, and `Kernel#exit`,
//! `#exit!`, and `#abort` as CRuby's. Upstream keeps these in `mruby-exit`, a core gem
//! of its own apart from the VM; mruby 4.1's `mrblib` carries the same.
//!
//! A `SystemExit` keeps its status as `@status`, as mruby 4.1's `exit`
//! does; one mruby's own `exit` raised keeps it where only
//! `Exception::exit_status` reads it.

use beni::convert::FromValue;
use beni::scan_args::scan_args;
use beni::{
    Error, Exception, ExceptionClass, Float, Integer, IntoValue, Module, Mrb, Object, Qfalse,
    Qtrue, RString, ReprValue, TryConvert, Value,
};

use crate::convert::{check_funcall, num2int, string_value_of};
use crate::io::{puts_lines, write_one};

/// The gem-init step named after upstream's `mruby-exit`. A guest built
/// without it has no `SystemExit` and no `exit` to patch.
pub(crate) fn init(mrb: &Mrb) -> Result<(), Error> {
    let Ok(system_exit) = mrb.exc_get(c"SystemExit") else {
        return Ok(());
    };
    system_exit.define_method(mrb, c"status", beni::method!(system_exit_status, 0))?;
    system_exit.define_method(mrb, c"success?", beni::method!(system_exit_success_p, 0))?;
    system_exit.define_singleton_method(mrb, c"new", beni::method!(system_exit_new, -1))?;
    let kernel = mrb.define_module(c"Kernel")?;
    kernel.define_private_method(mrb, c"exit", beni::method!(kernel_exit, -1))?;
    kernel.define_private_method(mrb, c"exit!", beni::method!(kernel_exit_bang, -1))?;
    kernel.define_private_method(mrb, c"abort", beni::method!(kernel_abort, -1))?;
    Ok(())
}

/// The status a `SystemExit` ends a process with, 0 for one carrying none.
fn status_of(mrb: &Mrb, exc: Exception) -> Result<i32, Error> {
    if exc.is_exit() {
        return exc.exit_status(mrb);
    }
    let held = exc.ivar_get::<_, Value>(mrb, c"@status")?;
    Integer::from_value(held).map_or(Ok(0), |status| i32::try_convert(status.as_value(), mrb))
}

/// The status `status` names, as CRuby's `exit_status_code` reads one:
/// `true` is 0, `false` 1, and anything else as `NUM2INT` reads it.
fn exit_status_code(mrb: &Mrb, status: Value) -> Result<i32, Error> {
    match () {
        _ if Qtrue::from_value(status).is_some() => Ok(0),
        _ if Qfalse::from_value(status).is_some() => Ok(1),
        // `num2int` keeps the value inside `int`'s range.
        _ => Ok(num2int(mrb, status)? as i32),
    }
}

/// The status a leading `SystemExit.new` argument names, as CRuby's
/// `exit_initialize` reads one: `true`, `false`, or what `rb_check_to_int`
/// answers, a Float among them as CRuby's `Float#to_int` truncates it;
/// `None` for an argument that is the message instead.
fn leading_status(mrb: &Mrb, value: Value) -> Result<Option<i32>, Error> {
    let status = match () {
        _ if Qtrue::from_value(value).is_some() || Qfalse::from_value(value).is_some() => {
            Some(value)
        }
        _ if Integer::from_value(value).is_some() || Float::from_value(value).is_some() => {
            Some(value)
        }
        _ if value.is_nil() => None,
        _ => {
            check_funcall(mrb, value, c"to_int")?.filter(|int| Integer::from_value(*int).is_some())
        }
    };
    status
        .map(|status| exit_status_code(mrb, status))
        .transpose()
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
/// argument naming a status is the status, as CRuby's `exit_initialize`
/// takes it.
fn system_exit_new(mrb: &Mrb, self_: Value, _args: &[Value]) -> Result<Value, Error> {
    let args = scan_args::<(), (Option<Value>, Option<Value>), (), (), (), ()>(mrb)?;
    let class = ExceptionClass::try_convert(self_, mrb)?;
    let leading = args
        .optional
        .0
        .map(|first| leading_status(mrb, first))
        .transpose()?
        .flatten();
    let (status, message) = match (leading, args.optional) {
        (Some(status), (_, message)) => (status, message),
        (None, (message, _)) => (0, message),
    };
    // A `nil` message reads as the class's name, as CRuby's `exc_to_s`.
    let message = match message.filter(|message| !message.is_nil()) {
        Some(message) => message.funcall::<_, _, RString>(mrb, c"to_s", ())?,
        None => class
            .as_value()
            .funcall::<_, _, RString>(mrb, c"to_s", ())?,
    };
    system_exit(mrb, class, status, message)
}

/// `exit(status = true)`: raise a `SystemExit` ending with the status, as
/// CRuby's does, a status past an `int` raising `RangeError` first.
fn kernel_exit(mrb: &Mrb, _self: Value, _args: &[Value]) -> Result<Value, Error> {
    let args = scan_args::<(), (Option<Value>,), (), (), (), ()>(mrb)?;
    let status = args
        .optional
        .0
        .map_or(Ok(0), |status| exit_status_code(mrb, status))?;
    let class = mrb.exc_get(c"SystemExit")?;
    let exc = system_exit(mrb, class, status, mrb.str_new_static(b"exit"))?;
    Err(Error::Exception(exc))
}

/// `abort(message = nil)`: write the message to `$stderr` as `puts` lays
/// it out and raise a `SystemExit` ending with 1 and saying it, as CRuby's
/// `rb_f_abort`. Bare, it ends with 1 as `exit(false)` does; CRuby first
/// prints `$!`, which mruby never sets.
fn kernel_abort(mrb: &Mrb, _self: Value, _args: &[Value]) -> Result<Value, Error> {
    let args = scan_args::<(), (Option<Value>,), (), (), (), ()>(mrb)?;
    let class = mrb.exc_get(c"SystemExit")?;
    let message = match args.optional.0 {
        Some(message) => {
            let message = string_value_of(mrb, message)?;
            let out = mrb.gv_get(c"$stderr")?;
            puts_lines(mrb, &[message.as_value()], &mut |line| {
                write_one(mrb, out, line)
            })?;
            message
        }
        None => mrb.str_new_static(b"exit"),
    };
    Err(Error::Exception(system_exit(mrb, class, 1, message)?))
}

/// The status a process ending with `status` reports, as Linux's
/// `exit_group` keeps only its low byte.
fn reported_status_of(status: i32) -> i32 {
    status & 0xff
}

/// `exit!(status = false)`: end the process at once, running no `ensure`,
/// as CRuby's does.
fn kernel_exit_bang(mrb: &Mrb, _self: Value, _args: &[Value]) -> Result<Value, Error> {
    let args = scan_args::<(), (Option<Value>,), (), (), (), ()>(mrb)?;
    let status = args
        .optional
        .0
        .map_or(Ok(1), |status| exit_status_code(mrb, status))?;
    std::process::exit(reported_status_of(status))
}

fn status(mrb: &Mrb, self_: Value) -> Result<i32, Error> {
    Exception::from_value(self_).map_or(Ok(0), |exc| status_of(mrb, exc))
}

fn system_exit_status(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(i64::from(status(mrb, self_)?).into_value(mrb))
}

fn system_exit_success_p(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok((status(mrb, self_)? == 0).into_value(mrb))
}
