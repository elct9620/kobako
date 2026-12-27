//! Implicit-receiver output — `Kernel#print` / `#puts` / `#printf` / `#p` /
//! `#putc` / `#warn`, registered private on the `Kernel` module and reaching
//! the assignable `$stdout` / `$stderr` globals at call time, so a script can
//! rebind either channel to any object answering `write`, as CRuby's do.
//!
//! The input half — `#gets` / `#readline` / `#readlines` — reads as CRuby's
//! `ARGF` does: `$stdin` while `ARGV` names no file, and once it names one,
//! each file it names in turn, shifted off as it opens. The
//! guest has no `ARGF` object; `STDIN` carries where it reads in ivars no
//! script lists.
//!
//! The writers register private, so `42.puts("x")` does not dispatch.
//! `Mrb::define_module` returns the existing core module, so the `Kernel`
//! lookup is the same idempotent call every gem uses.

use beni::prelude::*;
use beni::scan_args::{get_kwargs, scan_args};
use beni::value::qnil;
use beni::{Error, IntoValue, Mrb, RArray, RHash, RString, Value};

use crate::convert::responds_to;
use crate::io::{is_closed, p_to, print_to, printf_to, putc_to, puts_lines, puts_to};
use crate::values::{ivar_get, ivar_set};

/// The gem-init step named after mruby's own `mrb_init_kernel`.
pub(crate) fn init(mrb: &Mrb) -> Result<(), beni::Error> {
    let kernel = mrb.define_module(c"Kernel")?;
    kernel.define_private_method(mrb, c"print", beni::method!(kernel_print, -1))?;
    kernel.define_private_method(mrb, c"puts", beni::method!(kernel_puts, -1))?;
    kernel.define_private_method(mrb, c"printf", beni::method!(kernel_printf, -1))?;
    kernel.define_private_method(mrb, c"p", beni::method!(kernel_p, -1))?;
    kernel.define_private_method(mrb, c"putc", beni::method!(kernel_putc, 1))?;
    kernel.define_private_method(mrb, c"warn", beni::method!(kernel_warn, -1))?;
    kernel.define_private_method(mrb, c"gets", beni::method!(kernel_gets, -1))?;
    kernel.define_private_method(mrb, c"readline", beni::method!(kernel_readline, -1))?;
    kernel.define_private_method(mrb, c"readlines", beni::method!(kernel_readlines, -1))?;
    Ok(())
}

/// Refuse a reader called on what `$stdin` holds: an object bound there with
/// no `reader` of its own answers with Kernel's private one, which would ask
/// it again. CRuby's `ARGF` calls it as a public method, which refuses.
fn ensure_not_stdin(mrb: &Mrb, self_: Value, reader: &str) -> Result<(), Error> {
    if !is_same_object(self_, global(mrb, c"$stdin")?) {
        return Ok(());
    }
    Err(crate::errno::to_error(
        mrb,
        mrb.exception_no_method_error(),
        &format!(
            "private method '{reader}' called for {}",
            self_.classname(mrb)
        ),
    ))
}

/// The next line Kernel's readers read, kept in `$_` too, as `rb_f_gets`
/// keeps it.
fn kernel_gets(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    ensure_not_stdin(mrb, self_, "gets")?;
    let line = if reads_files(mrb)? {
        take_file_line(mrb, args)?
    } else {
        global(mrb, c"$stdin")?.funcall(mrb, c"gets", args)?
    };
    mrb.gv_set(c"$_", line)?;
    Ok(line)
}

/// As `gets`, raising `EOFError` at the end.
fn kernel_readline(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    ensure_not_stdin(mrb, self_, "readline")?;
    let line = if reads_files(mrb)? {
        take_file_line(mrb, args)?
    } else {
        global(mrb, c"$stdin")?.funcall(mrb, c"readline", args)?
    };
    if line.is_nil() {
        return Err(crate::errno::eof_error(mrb));
    }
    mrb.gv_set(c"$_", line)?;
    Ok(line)
}

/// Every line left to read.
fn kernel_readlines(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    ensure_not_stdin(mrb, self_, "readlines")?;
    if !reads_files(mrb)? {
        return global(mrb, c"$stdin")?.funcall(mrb, c"readlines", args);
    }
    let lines = mrb.ary_new();
    loop {
        let line = take_file_line(mrb, args)?;
        if line.is_nil() {
            return Ok(lines.as_value());
        }
        lines.push(mrb, line)?;
    }
}

/// Whether Kernel's readers read the files `ARGV` names, as
/// `argf_next_argv` decides it: `$stdin` while `ARGV` names none, and the
/// files from the first read that finds one named, for good.
fn reads_files(mrb: &Mrb) -> Result<bool, Error> {
    let carrier = argf_carrier(mrb)?;
    if ivar_get(mrb, carrier, c"argf_reads_files")?.to_bool() {
        return Ok(true);
    }
    let reads_files = argv(mrb)?.is_some_and(|argv| !argv.is_empty());
    if reads_files {
        ivar_set(mrb, carrier, c"argf_reads_files", true.into_value(mrb))?;
    }
    Ok(reads_files)
}

/// Where Kernel keeps where it reads: `STDIN`, the source `ARGF` starts
/// from, an IO whose ivars no script lists.
fn argf_carrier(mrb: &Mrb) -> Result<Value, Error> {
    mrb.class_object().const_get(mrb, c"STDIN")
}

/// Take the next line of the file being read, opening the next file
/// `ARGV` names at the end of each, `-` for `$stdin`; `nil` once none is
/// left.
fn take_file_line(mrb: &Mrb, args: &[Value]) -> Result<Value, Error> {
    let carrier = argf_carrier(mrb)?;
    loop {
        let mut file = ivar_get(mrb, carrier, c"argf_file")?;
        if file.is_nil() {
            let path: Value = match argv(mrb)? {
                Some(argv) => argv.shift(mrb)?,
                None => qnil().as_value(),
            };
            if path.is_nil() {
                return Ok(qnil().as_value());
            }
            let is_stdin = RString::from_value(path)
                .is_some_and(|path| crate::convert::bytes_of(mrb, path) == b"-");
            file = if is_stdin {
                global(mrb, c"$stdin")?
            } else {
                mrb.class_get(c"File")?.funcall(mrb, c"open", [path])?
            };
            ivar_set(mrb, carrier, c"argf_file", file)?;
        }
        let line: Value = file.funcall(mrb, c"gets", args)?;
        if !line.is_nil() {
            return Ok(line);
        }
        if !file.funcall::<_, _, bool>(mrb, c"equal?", [global(mrb, c"$stdin")?])? {
            file.funcall::<_, _, Value>(mrb, c"close", ())?;
        }
        ivar_set(mrb, carrier, c"argf_file", qnil().as_value())?;
    }
}

/// The `ARGV` the script was given, `None` for a run that set none.
fn argv(mrb: &Mrb) -> Result<Option<RArray>, Error> {
    let object = mrb.class_object();
    if !object.const_defined(mrb, c"ARGV") {
        return Ok(None);
    }
    Ok(RArray::from_value(
        object.const_get::<_, Value>(mrb, c"ARGV")?,
    ))
}

/// An unset global reads as `nil`, so the call that follows raises
/// `NoMethodError`.
fn global(mrb: &Mrb, name: &core::ffi::CStr) -> Result<Value, Error> {
    mrb.gv_get(name)
}

/// The stream `$stdout` or `$stderr` holds, refused where it has no `write`,
/// as CRuby's `must_respond_to` refuses the assignment. mruby assigns a
/// global with no hook, so the first writer to use it is what refuses.
fn writable(mrb: &Mrb, name: &core::ffi::CStr) -> Result<Value, Error> {
    let out = global(mrb, name)?;
    if out.respond_to(mrb, c"write") || responds_to(mrb, out, "write")? {
        return Ok(out);
    }
    Err(crate::errno::to_error(
        mrb,
        mrb.exception_type_error(),
        &format!(
            "{} must have write method, {} given",
            name.to_string_lossy(),
            out.classname(mrb)
        ),
    ))
}

/// Each argument written to `$stdout` through its `write`, as `rb_f_print`.
fn kernel_print(mrb: &Mrb, _self: Value, args: &[Value]) -> Result<Value, Error> {
    print_to(mrb, writable(mrb, c"$stdout")?, args)?;
    Ok(qnil().as_value())
}

/// Handed to `$stdout.puts`, as `rb_f_puts` forwards to a rebound `$stdout`.
/// One with no `puts` of its own answers with this very method, which then
/// writes through its `write`.
fn kernel_puts(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let out = writable(mrb, c"$stdout")?;
    if is_same_object(self_, out) {
        puts_to(mrb, out, args)?;
        return Ok(qnil().as_value());
    }
    out.funcall(mrb, c"puts", args)
}

/// Whether `a` and `b` are one object, whatever `==` says of them.
fn is_same_object(a: Value, b: Value) -> bool {
    a.object_id() == b.object_id()
}

/// Nothing for no arguments; a leading String formats to `$stdout`, and
/// anything else leading is where the rest is written, as `rb_f_printf`.
fn kernel_printf(mrb: &Mrb, _self: Value, args: &[Value]) -> Result<Value, Error> {
    match args {
        [] => {}
        [format, ..] if RString::from_value(*format).is_some() => {
            printf_to(mrb, writable(mrb, c"$stdout")?, args)?;
        }
        [out, rest @ ..] => printf_to(mrb, *out, rest)?,
    }
    Ok(qnil().as_value())
}

fn kernel_p(mrb: &Mrb, _self: Value, args: &[Value]) -> Result<Value, Error> {
    p_to(mrb, writable(mrb, c"$stdout")?, args)
}

/// Answers `obj`, as `Kernel#putc` answers what `IO#putc` does, and reaches
/// a rebound `$stdout` as `puts` does.
fn kernel_putc(mrb: &Mrb, self_: Value, obj: Value) -> Result<Value, Error> {
    let out = writable(mrb, c"$stdout")?;
    if is_same_object(self_, out) {
        return putc_to(mrb, out, obj);
    }
    out.funcall(mrb, c"putc", [obj])
}

/// The messages laid out as `puts` lays them out, written to `$stderr` in one
/// `write`, as `rb_warn_m` hands `Warning.warn` one String; nothing for no
/// message. A Hash passed as a message is one, and a keyword other than
/// `uplevel:` and `category:` raises, as CRuby's `warn` declares only those;
/// both are read as nothing, since the guest names no caller's location and
/// filters no category.
fn kernel_warn(mrb: &Mrb, _self: Value, _args: &[Value]) -> Result<Value, Error> {
    let args = scan_args::<(), (), RArray, (), RHash, ()>(mrb)?;
    get_kwargs::<_, (), (Option<Value>, Option<Value>), ()>(
        mrb,
        args.keywords,
        &[],
        &["uplevel", "category"],
    )?;
    let messages: Vec<Value> = args.splat.iter(mrb).collect();
    if messages.is_empty() {
        return Ok(qnil().as_value());
    }
    let mut text = Vec::new();
    puts_lines(mrb, &messages, &mut |line| {
        let line = line.to_r_string(mrb)?;
        // SAFETY: the bytes are copied out before the next mruby call.
        text.extend_from_slice(unsafe { line.as_slice(mrb) });
        Ok(())
    })?;
    write_error(mrb, &text)?;
    Ok(qnil().as_value())
}

/// Write `text` where CRuby's `rb_write_error_str` writes: straight to
/// descriptor 2 while `$stderr` is the original `STDERR`, or once that one
/// is closed, since descriptors 0 to 2 outlive their streams; otherwise
/// through `$stderr`'s `write`. A script that removed `STDERR` leaves
/// descriptor 2.
fn write_error(mrb: &Mrb, text: &[u8]) -> Result<(), Error> {
    use std::io::Write;

    let out = global(mrb, c"$stderr")?;
    let original = mrb
        .class_object()
        .const_get::<_, Value>(mrb, c"STDERR")
        .ok();
    if original.is_none_or(|original| out.is_equal(mrb, original) || is_closed(mrb, original)) {
        // A failed write has nowhere left to report, as CRuby's `fwrite`.
        let _ = std::io::stderr().write_all(text);
        return Ok(());
    }
    let text = mrb.str_new(text)?.as_value();
    writable(mrb, c"$stderr")?.funcall::<_, _, Value>(mrb, c"write", [text])?;
    Ok(())
}
