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
//! Preamble that fails to boot answers as the Panic `eval` would.

use std::io::Write;

use beni::{IntoValue, ReprValue};
use kobako_transport::envelope::{Outcome, Panic, Preamble};

use super::{boot, panic};
use crate::runtime::{system_exit, Kobako};

/// The status of a run that named no program.
const NO_PROGRAM: i64 = 2;

pub(crate) fn main<G: crate::MrbGuest>(preamble: Preamble) -> Outcome {
    run_process::<G>(&preamble).unwrap_or_else(Outcome::Panic)
}

/// What the arguments ask: the program and the name it runs under, and
/// `ARGV`.
struct Invocation {
    script: Vec<u8>,
    filename: std::ffi::CString,
    argv: Vec<String>,
}

/// Why the arguments name nothing to run, with the status it ends with.
struct Refusal {
    message: String,
    status: i64,
}

impl Refusal {
    fn new(message: impl Into<String>, status: i64) -> Self {
        Refusal {
            message: message.into(),
            status,
        }
    }
}

/// Parse `args`, past the program name `args_get` puts first, as `ruby`
/// does, taking only `-e`, a path, and `--`. Each `-e` adds a line to the
/// program, its code given apart or joined to the switch.
fn parse(args: Vec<String>) -> Result<Invocation, Refusal> {
    let mut rest = args.into_iter().skip(1).peekable();
    let mut code: Option<Vec<u8>> = None;
    while let Some(arg) = rest.next_if(|arg| arg.starts_with('-') && arg.len() > 1) {
        let line = match arg.as_str() {
            "--" => break,
            "-e" => rest
                .next()
                .ok_or_else(|| Refusal::new("no code specified for -e (RuntimeError)", 1))?,
            joined if joined.starts_with("-e") => joined[2..].to_owned(),
            switch => {
                return Err(Refusal::new(
                    format!("invalid option {switch} (RuntimeError)"),
                    1,
                ))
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
                Refusal::new(
                    "no program given; the standard input is the script's data",
                    NO_PROGRAM,
                )
            })?;
            let script = std::fs::read(&path).map_err(|err| {
                Refusal::new(format!("{} -- {path} (LoadError)", reason_of(&err)), 1)
            })?;
            let filename = std::ffi::CString::new(path)
                .map_err(|_| Refusal::new("a program path holds a NUL byte (ArgumentError)", 1))?;
            (script, filename)
        }
    };
    Ok(Invocation {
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

fn run_process<G: crate::MrbGuest>(preamble: &Preamble) -> Result<Outcome, Panic> {
    use beni::Ccontext;

    let kobako = boot::enter::<G>(preamble)?;
    let mrb = kobako.mrb();

    let args: Vec<String> = std::env::args().collect();
    // Named by the program name it was handed, as `ruby` names its own.
    let program = args.first().cloned().unwrap_or_default();
    let invocation = match parse(args) {
        Ok(invocation) => invocation,
        Err(refusal) => {
            let _ = writeln!(std::io::stderr(), "{program}: {}", refusal.message);
            return Ok(status_outcome::<G>(&kobako, refusal.status));
        }
    };
    set_program(&kobako, &invocation)?;

    let result = {
        let mut cxt =
            Ccontext::new(mrb).ok_or_else(|| panic::boot_panic(boot::CONTEXT_FAILED_MESSAGE))?;
        cxt.filename(&invocation.filename)
            .load_nstring::<beni::Value>(&invocation.script)
    };
    let status = match result {
        Ok(_) => 0,
        Err(err) => match exit_of(mrb, &err) {
            Some(exc) => system_exit::status_of(mrb, exc)
                .map(system_exit::reported)
                .map_err(|err| panic::panic_from_error(&kobako, err))?
                .into(),
            None => {
                report_escape(&kobako, &invocation.filename, err);
                1
            }
        },
    };
    Ok(status_outcome::<G>(&kobako, status))
}

/// The `SystemExit` that escaped the program, which ends it with its status
/// and writes nothing, as `ruby` ends.
fn exit_of(mrb: &beni::Mrb, err: &beni::Error) -> Option<beni::Exception> {
    use beni::convert::FromValue;

    let system_exit = mrb.exc_get(c"SystemExit").ok()?;
    match err {
        beni::Error::Exception(raised) if err.is_kind_of(mrb, system_exit) => {
            beni::Exception::from_value(*raised)
        }
        _ => None,
    }
}

/// `ARGV`, and `$0` with `$PROGRAM_NAME` as the same String, as `ruby` sets
/// them before the program runs.
fn set_program(kobako: &Kobako, invocation: &Invocation) -> Result<(), Panic> {
    let mrb = kobako.mrb();
    let to_panic = |err| panic::panic_from_error(kobako, err);
    let argv = mrb.ary_new();
    for arg in &invocation.argv {
        let arg = mrb.str_new(arg.as_bytes()).map_err(to_panic)?;
        argv.push(mrb, arg.as_value()).map_err(to_panic)?;
    }
    mrb.define_global_const(c"ARGV", argv.as_value())
        .map_err(to_panic)?;
    let name = mrb
        .str_new(invocation.filename.as_bytes())
        .map_err(to_panic)?;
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
    let _ = writeln!(std::io::stderr(), "{line}");
}

fn status_outcome<G: crate::MrbGuest>(kobako: &Kobako, status: i64) -> Outcome {
    panic::value_outcome::<G>(kobako, status.into_value(kobako.mrb()))
}
