//! The `main` downcall — the guest run as a process.
//!
//! The arguments come through WASI's `args_get`, so the guest parses them
//! as `ruby` does: `-e code` or a script path, then the rest into `ARGV`,
//! with `--` ending the switches. The standard input is the script's data,
//! never its source, so a run naming no program is refused.
//!
//! The answer is the exit status as an Integer on the ok arm: 0 when the
//! script ends, the status its `exit` gives when a `SystemExit` escapes, 1
//! with the message on the standard error when another exception escapes
//! it or an argument is wrong, and 2 when no program is named. A
//! Preamble that fails to boot, or a failed allocation's `NoMemoryError`,
//! answers as the Panic `eval` would.

use std::io::Write;

use beni::{IntoValue, ReprValue};
use kobako_transport::envelope::{OkMessage, Outcome, Panic, Preamble};

use super::{boot, panic};
use crate::runtime::Kobako;

/// The status of a run that named no program.
const NO_PROGRAM: i64 = 2;

pub(crate) fn main<G: crate::MrbGuest>(preamble: &Preamble) -> Outcome<OkMessage> {
    boot::with_vm::<G, _>(|kobako| run_process::<G>(kobako, preamble))
        .unwrap_or_else(Outcome::Panic)
}

/// What the arguments ask: the program and the name it runs under, and
/// `ARGV`.
struct Program {
    script: Vec<u8>,
    filename: std::ffi::CString,
    argv: Vec<String>,
}

/// Why the arguments name nothing to run, with the status it ends with.
struct ParseError {
    message: String,
    status: i64,
}

impl ParseError {
    fn new(message: impl Into<String>, status: i64) -> Self {
        ParseError {
            message: message.into(),
            status,
        }
    }
}

/// Parse `args`, past the program name `args_get` puts first, as `ruby`
/// does, taking only `-e`, a path, and `--`. Each `-e` adds a line to the
/// program, its code given apart or joined to the switch.
fn parse(args: Vec<String>) -> Result<Program, ParseError> {
    let mut rest = args.into_iter().skip(1).peekable();
    let mut code: Option<Vec<u8>> = None;
    while let Some(arg) = rest.next_if(|arg| arg.starts_with('-') && arg.len() > 1) {
        let line = match arg.as_str() {
            "--" => break,
            "-e" => rest
                .next()
                .ok_or_else(|| ParseError::new("no code specified for -e (RuntimeError)", 1))?,
            arg if arg.starts_with("-e") => arg[2..].to_owned(),
            switch => {
                return Err(ParseError::new(
                    format!("invalid option {switch} (RuntimeError)"),
                    1,
                ));
            }
        };
        match &mut code {
            Some(script) => {
                script.push(b'\n');
                script.extend_from_slice(line.as_bytes());
            }
            None => code = Some(line.into_bytes()),
        }
    }
    let (script, filename) = match code {
        Some(script) => (script, c"-e".to_owned()),
        None => {
            // `-` names the standard input as the program, which it never is.
            let path = rest.next().filter(|path| path != "-").ok_or_else(|| {
                ParseError::new(
                    "no program given; the standard input is the script's data",
                    NO_PROGRAM,
                )
            })?;
            let script = std::fs::read(&path).map_err(|err| {
                ParseError::new(format!("{} -- {path} (LoadError)", reason_of(&err)), 1)
            })?;
            let filename = std::ffi::CString::new(path).map_err(|_| {
                ParseError::new("a program path holds a NUL byte (ArgumentError)", 1)
            })?;
            (script, filename)
        }
    };
    Ok(Program {
        script,
        filename,
        argv: rest.collect(),
    })
}

/// What `err` says went wrong, as `strerror` words its errno.
fn reason_of(err: &std::io::Error) -> String {
    let Some(errno) = err.raw_os_error() else {
        return err.to_string();
    };
    // SAFETY: wasi-libc's `strerror` answers a NUL-terminated string it
    // owns for any errno, which is read before the next call.
    unsafe { std::ffi::CStr::from_ptr(strerror(errno)) }
        .to_string_lossy()
        .into_owned()
}

unsafe extern "C" {
    /// wasi-libc `strerror(3)`. Declared locally because this is a libc
    /// concern, not a mruby concern, so beni's mruby-only scope keeps out
    /// of it.
    fn strerror(errnum: core::ffi::c_int) -> *const core::ffi::c_char;
}

fn run_process<G: crate::MrbGuest>(
    kobako: &Kobako,
    preamble: &Preamble,
) -> Result<Outcome<OkMessage>, Panic> {
    use beni::Ccontext;

    boot::enter::<G>(kobako, preamble)?;
    let mrb = kobako.mrb();

    let args: Vec<String> = std::env::args().collect();
    // Named by the program name it was handed, as `ruby` names its own.
    let program_name = args.first().cloned().unwrap_or_default();
    let program = match parse(args) {
        Ok(program) => program,
        Err(err) => {
            let _ = writeln!(std::io::stderr(), "{program_name}: {}", err.message);
            return Ok(status_outcome::<G>(kobako, err.status));
        }
    };
    set_program(kobako, &program)?;

    let result = {
        let mut cxt =
            Ccontext::new(mrb).ok_or_else(|| panic::boot_panic(boot::CONTEXT_FAILED_MESSAGE))?;
        cxt.filename(&program.filename)
            .load_nstring::<beni::Value>(&program.script)
    };
    let status = match result {
        Ok(_) => 0,
        Err(err) if is_allocation_failure(mrb, &err) => {
            return Err(panic::load_panic(kobako, &program.filename, err));
        }
        Err(err) => match exit_of(mrb, &err) {
            Some(exc) => exit_status_of(mrb, exc)
                .map_err(|err| panic::panic_from_error(kobako, err))?
                .into(),
            None => {
                report_escape(kobako, &program.filename, err);
                1
            }
        },
    };
    Ok(status_outcome::<G>(kobako, status))
}

/// Whether the program ended as mruby failed an allocation, raising the
/// `NoMemoryError` it keeps for that: the run ends as a panic, as `eval`
/// ends, so the host blames a memory budget that refused a growth. A
/// `NoMemoryError` the script raised itself ends it with status 1, as
/// `ruby` ends.
fn is_allocation_failure(mrb: &beni::Mrb, err: &beni::Error) -> bool {
    use beni::sys::AsRawValue;

    let beni::Error::Exception(exc) = err else {
        return false;
    };
    // SAFETY: a raised exception is an object, and `nomem_err` is the
    // state's own, read while the state lives.
    unsafe { beni::sys::mrb_obj_ptr_func(exc.as_raw()) == (*mrb.as_ptr()).nomem_err }
}

/// The `SystemExit` that escaped the program, which ends it with its status
/// and writes nothing, as `ruby` ends.
fn exit_of(mrb: &beni::Mrb, err: &beni::Error) -> Option<beni::Exception> {
    use beni::convert::FromValue;

    let system_exit = mrb.exc_get(c"SystemExit").ok()?;
    match err {
        beni::Error::Exception(exc) if err.is_kind_of(mrb, system_exit) => {
            beni::Exception::from_value(*exc)
        }
        _ => None,
    }
}

/// The status the process ends with for `exc`, read without dispatch, so a
/// script redefining `#status` changes nothing, as `ruby` reads its own
/// field: the one mruby 4.0's `exit` kept, or `@status`, where mruby 4.1's
/// `exit` keeps it, 0 for none or for one past 64 bits. Linux's
/// `exit_group` keeps only its low byte, of an `@status` past an int too,
/// as mruby's `MRB_EXC_EXIT_STATUS` casts one.
fn exit_status_of(mrb: &beni::Mrb, exc: beni::Exception) -> Result<i32, beni::Error> {
    use beni::convert::FromValue;
    use beni::{Integer, Object, Value};

    let status = if exc.is_exit() {
        i64::from(exc.exit_status(mrb)?)
    } else {
        let status: Value = exc.ivar_get(mrb, c"@status")?;
        Integer::from_value(status).map_or(0, |status| status.to_i64(mrb).unwrap_or(0))
    };
    Ok((status & 0xff) as i32)
}

/// `ARGV`, and `$0` with `$PROGRAM_NAME` as the same String, as `ruby` sets
/// them before the program runs.
fn set_program(kobako: &Kobako, program: &Program) -> Result<(), Panic> {
    let mrb = kobako.mrb();
    let to_panic = |err| panic::panic_from_error(kobako, err);
    let argv = mrb.ary_new();
    for arg in &program.argv {
        let arg = mrb.str_new(arg.as_bytes()).map_err(to_panic)?;
        argv.push(mrb, arg.as_value()).map_err(to_panic)?;
    }
    mrb.define_global_const(c"ARGV", argv.as_value())
        .map_err(to_panic)?;
    let name = mrb.str_new(program.filename.as_bytes()).map_err(to_panic)?;
    mrb.gv_set(c"$0", name.as_value()).map_err(to_panic)?;
    mrb.gv_set(c"$PROGRAM_NAME", name.as_value())
        .map_err(to_panic)
}

/// What escaped the program, written to the standard error as `ruby`
/// writes it: where it was raised, its message, and its class.
fn report_escape(kobako: &Kobako, filename: &core::ffi::CStr, err: beni::Error) {
    let line = match err {
        beni::Error::Exception(exc) => {
            let (class, message, backtrace) = panic::exception_fields(kobako, exc);
            let at = backtrace
                .first()
                .cloned()
                .unwrap_or_else(|| filename.to_string_lossy().into_owned());
            format!("{at}: {message} ({class})")
        }
        other => {
            let error = panic::load_panic(kobako, filename, other).error;
            format!(
                "{}: {} ({})",
                filename.to_string_lossy(),
                error.message,
                error.name
            )
        }
    };
    write_error(kobako.mrb(), &format!("{line}\n"));
}

/// Write `text` where `ruby` writes an escaping error, as
/// `rb_write_error_str`: straight to descriptor 2 while `$stderr` is the
/// original `STDERR`, or once that one is closed, or with no IO in the
/// guest; otherwise through `$stderr`'s `write`. A failed write has
/// nowhere left to report.
fn write_error(mrb: &beni::Mrb, text: &str) {
    use beni::{Module, Value};

    let out = mrb
        .gv_get(c"$stderr")
        .unwrap_or_else(|_| beni::value::qnil().as_value());
    let original = mrb
        .class_object()
        .const_get::<_, Value>(mrb, c"STDERR")
        .ok();
    let to_descriptor = out.is_nil()
        || original.is_none_or(|original| {
            out.is_equal(mrb, original)
                || original
                    .funcall::<_, [Value; 0], bool>(mrb, c"closed?", [])
                    .unwrap_or(true)
        });
    if to_descriptor {
        let _ = std::io::stderr().write_all(text.as_bytes());
        return;
    }
    if let Ok(text) = mrb.str_new(text.as_bytes()) {
        let _ = out.funcall::<_, _, Value>(mrb, c"write", [text.as_value()]);
    }
}

fn status_outcome<G: crate::MrbGuest>(kobako: &Kobako, status: i64) -> Outcome<OkMessage> {
    panic::value_outcome::<G>(kobako, status.into_value(kobako.mrb()))
}
