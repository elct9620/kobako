//! `IOError`, `EOFError`, `SystemCallError`, and the `Errno` classes a
//! file operation raises, mirroring CRuby's hierarchy with mruby-errno's
//! wording: `Errno::ENOENT` reads "No such file or directory - path".

use std::io;

use beni::prelude::*;
use beni::value::qnil;
use beni::{
    Error, Exception, ExceptionClass, Integer, IntoValue, Mrb, Qfalse, Qtrue, RString, Value,
};

use crate::wasi::wasi::io::streams::StreamError;

/// One `Errno` class: its name, the WASI errno it answers when WASI has
/// one, the number CRuby on Linux gives it as `Errno`, and its message.
struct Code {
    name: &'static core::ffi::CStr,
    wasi: Option<i32>,
    linux: i32,
    message: &'static str,
}

const fn code(
    name: &'static core::ffi::CStr,
    wasi: i32,
    linux: i32,
    message: &'static str,
) -> Code {
    Code {
        name,
        wasi: Some(wasi),
        linux,
        message,
    }
}

/// A class for an errno WASI has no code for, which only a host's POSIX name
/// for a failure reaches.
const fn host_code(name: &'static core::ffi::CStr, linux: i32, message: &'static str) -> Code {
    Code {
        name,
        wasi: None,
        linux,
        message,
    }
}

const CODES: &[Code] = &[
    code(c"EACCES", 2, 13, "Permission denied"),
    code(c"EADDRINUSE", 3, 98, "Address already in use"),
    code(c"EADDRNOTAVAIL", 4, 99, "Cannot assign requested address"),
    code(
        c"EAFNOSUPPORT",
        5,
        97,
        "Address family not supported by protocol",
    ),
    code(c"EAGAIN", 6, 11, "Resource temporarily unavailable"),
    code(c"EALREADY", 7, 114, "Operation already in progress"),
    code(c"EBADF", 8, 9, "Bad file descriptor"),
    code(c"EBUSY", 10, 16, "Device or resource busy"),
    code(c"ECONNABORTED", 13, 103, "Software caused connection abort"),
    code(c"ECONNREFUSED", 14, 111, "Connection refused"),
    code(c"ECONNRESET", 15, 104, "Connection reset by peer"),
    code(c"EDEADLK", 16, 35, "Resource deadlock avoided"),
    code(c"EDESTADDRREQ", 17, 89, "Destination address required"),
    code(c"EDQUOT", 19, 122, "Disk quota exceeded"),
    code(c"EEXIST", 20, 17, "File exists"),
    code(c"EFBIG", 22, 27, "File too large"),
    host_code(c"EHOSTDOWN", 112, "Host is down"),
    code(c"EHOSTUNREACH", 23, 113, "No route to host"),
    code(
        c"EILSEQ",
        25,
        84,
        "Invalid or incomplete multibyte or wide character",
    ),
    code(c"EINPROGRESS", 26, 115, "Operation now in progress"),
    code(c"EINTR", 27, 4, "Interrupted system call"),
    code(c"EINVAL", 28, 22, "Invalid argument"),
    code(c"EIO", 29, 5, "Input/output error"),
    code(
        c"EISCONN",
        30,
        106,
        "Transport endpoint is already connected",
    ),
    code(c"EISDIR", 31, 21, "Is a directory"),
    code(c"ELOOP", 32, 40, "Too many levels of symbolic links"),
    code(c"EMFILE", 33, 24, "Too many open files"),
    code(c"EMLINK", 34, 31, "Too many links"),
    code(c"EMSGSIZE", 35, 90, "Message too long"),
    code(c"ENAMETOOLONG", 37, 36, "File name too long"),
    code(c"ENETDOWN", 38, 100, "Network is down"),
    code(c"ENETUNREACH", 40, 101, "Network is unreachable"),
    code(c"ENFILE", 41, 23, "Too many open files in system"),
    code(c"ENOBUFS", 42, 105, "No buffer space available"),
    code(c"ENODEV", 43, 19, "No such device"),
    host_code(c"ENONET", 64, "Machine is not on the network"),
    code(c"ENOENT", 44, 2, "No such file or directory"),
    code(c"ENOMEM", 48, 12, "Cannot allocate memory"),
    code(c"ENOPROTOOPT", 50, 92, "Protocol not available"),
    code(c"ENOSPC", 51, 28, "No space left on device"),
    code(c"ENOTCONN", 53, 107, "Transport endpoint is not connected"),
    code(c"ENOTDIR", 54, 20, "Not a directory"),
    code(c"ENOTEMPTY", 55, 39, "Directory not empty"),
    code(c"ENOTSOCK", 57, 88, "Socket operation on non-socket"),
    code(c"ENOTSUP", 58, 95, "Operation not supported"),
    code(c"ENXIO", 60, 6, "No such device or address"),
    code(
        c"EOVERFLOW",
        61,
        75,
        "Value too large for defined data type",
    ),
    code(c"EPERM", 63, 1, "Operation not permitted"),
    code(c"EPIPE", 64, 32, "Broken pipe"),
    code(c"EROFS", 69, 30, "Read-only file system"),
    code(c"ESPIPE", 70, 29, "Illegal seek"),
    code(c"ESTALE", 72, 116, "Stale file handle"),
    code(c"ETIMEDOUT", 73, 110, "Connection timed out"),
    code(c"ETXTBSY", 74, 26, "Text file busy"),
    code(c"EXDEV", 75, 18, "Invalid cross-device link"),
];

/// The names Linux gives a number another class already stands for, each
/// beside that class, as CRuby's `set_syserr` defines a second name for a
/// number it has seen.
const ALIASES: &[(&core::ffi::CStr, &core::ffi::CStr)] = &[
    (c"EWOULDBLOCK", c"EAGAIN"),
    (c"EDEADLOCK", c"EDEADLK"),
    (c"EOPNOTSUPP", c"ENOTSUP"),
];

/// WASI's `ENOTCAPABLE`: a path outside every mounted filesystem. CRuby
/// names no such class, so it is raised as the denial it is.
const WASI_NOTCAPABLE: i32 = 76;

pub(crate) fn init(mrb: &Mrb) -> Result<(), Error> {
    let object = mrb.class_object();
    let io_error = object.define_error(mrb, c"IOError", mrb.exception_standard_error())?;
    object.define_error(mrb, c"EOFError", io_error)?;
    let system_call =
        object.define_error(mrb, c"SystemCallError", mrb.exception_standard_error())?;
    system_call.define_singleton_method(mrb, c"new", beni::method!(sce_s_new, -1))?;
    system_call.define_singleton_method(mrb, c"exception", beni::method!(sce_s_new, -1))?;
    system_call.define_method(mrb, c"errno", beni::method!(sce_errno, 0))?;
    let errno = mrb.define_module(c"Errno")?;
    for code in CODES {
        errno
            .define_error(mrb, code.name, system_call)?
            .const_set(mrb, c"Errno", code.linux)?;
    }
    for (alias, name) in ALIASES {
        let class: ExceptionClass = errno.const_get(mrb, *name)?;
        errno.const_set(mrb, *alias, class)?;
    }
    Ok(())
}

/// The `Errno` number a class stands for; `SystemCallError` itself, whose
/// `Errno` lookup reaches the module, stands for none.
fn to_number(mrb: &Mrb, class: Value) -> Option<i32> {
    ExceptionClass::from_value(class)?
        .const_get::<_, Value>(mrb, c"Errno")
        .ok()
        .and_then(Integer::from_value)
        .and_then(|number| number.to_i32(mrb).ok())
}

/// An Integer errno past the C `int` range raises `RangeError`, as CRuby's
/// does; anything else names no number.
fn errno_number(mrb: &Mrb, number: Value) -> Result<Option<i32>, Error> {
    Integer::from_value(number)
        .map(|_| crate::convert::num2int(mrb, number))
        .transpose()
}

/// `SystemCallError.new(message, errno = nil, func = nil)` and each `Errno`
/// class's `new(message = nil, func = nil)`, as CRuby's `syserr_initialize`
/// builds them: a lone Integer given `SystemCallError` is its number, the
/// message leads with the code's own and names `func` before the caller's
/// message, and a known number on `SystemCallError` answers its `Errno` class.
fn sce_s_new(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let own = to_number(mrb, self_);
    let arity = |expected: &str| {
        crate::errno::argument_error(
            mrb,
            &format!(
                "wrong number of arguments (given {}, expected {expected})",
                args.len()
            ),
        )
    };
    let (message, number, func) = match (own, args) {
        (Some(_), [_, _, _, ..]) => return Err(arity("0..2")),
        (Some(own), args) => (args.first().copied(), Some(own), args.get(1).copied()),
        (None, [] | [_, _, _, _, ..]) => return Err(arity("1..3")),
        (None, [number]) if Integer::from_value(*number).is_some() => {
            (None, errno_number(mrb, *number)?, None)
        }
        (None, [message]) => (Some(*message), None, None),
        (None, [message, number, rest @ ..]) => (
            Some(*message),
            errno_number(mrb, *number)?,
            rest.first().copied(),
        ),
    };
    let message = message.filter(|message| !message.is_nil());
    let func = func.filter(|func| !func.is_nil());
    let code = number.and_then(|number| CODES.iter().find(|code| code.linux == number));
    let class = match (own, code) {
        (None, Some(code)) => errno_class_by_name(mrb, code.name)?,
        _ => ExceptionClass::from_value(self_).ok_or_else(|| type_error(mrb, self_))?,
    };
    let mut text = match (code, number) {
        (Some(code), _) => code.message.to_string(),
        (None, Some(number)) => format!("Unknown error {number}"),
        (None, None) => "unknown error".to_string(),
    };
    if let Some(message) = message {
        let message = RString::from_value(message)
            .and_then(|text| text.to_string(mrb).ok())
            .ok_or_else(|| type_error(mrb, message))?;
        if let Some(func) = func {
            let func: String = func.funcall(mrb, c"to_s", ())?;
            text = format!("{text} @ {func}");
        }
        text = format!("{text} - {message}");
    }
    let exception = class.new_str(mrb, mrb.str_new(text.as_bytes())?);
    if let (None, Some(number)) = (code, number) {
        exception.ivar_set(mrb, c"@errno", number)?;
    }
    Ok(exception.as_value())
}

/// The number the error's class stands for, or the one it was built with.
fn sce_errno(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let class = self_.funcall(mrb, c"class", ())?;
    if let Some(number) = to_number(mrb, class) {
        return Ok(number.into_value(mrb));
    }
    match Exception::from_value(self_) {
        Some(exception) => exception.ivar_get(mrb, c"@errno"),
        None => Ok(qnil().as_value()),
    }
}

pub(crate) fn type_error(mrb: &Mrb, value: Value) -> Error {
    to_error(
        mrb,
        mrb.exception_type_error(),
        &format!(
            "no implicit conversion of {} into String",
            type_name_of(mrb, value)
        ),
    )
}

/// How a conversion's `TypeError` names `value`, as CRuby's
/// `convert_type_err` names nil, true, and false by value and anything else
/// by its class.
pub(crate) fn type_name_of(mrb: &Mrb, value: Value) -> String {
    if value.is_nil() {
        "nil".to_string()
    } else if Qtrue::from_value(value).is_some() {
        "true".to_string()
    } else if Qfalse::from_value(value).is_some() {
        "false".to_string()
    } else {
        value.classname(mrb)
    }
}

fn errno_class_by_name(mrb: &Mrb, name: &core::ffi::CStr) -> Result<ExceptionClass, Error> {
    mrb.module_get(c"Errno")?.const_get(mrb, name)
}

/// An exception of `class` carrying `message`, or the failure to reach the
/// class.
pub(crate) fn to_error(mrb: &Mrb, class: Result<ExceptionClass, Error>, message: &str) -> Error {
    match class {
        Ok(class) => Error::new(mrb, class, message),
        Err(err) => err,
    }
}

/// The `EOFError` a read raises at the end, as CRuby's.
pub(crate) fn eof_error(mrb: &Mrb) -> Error {
    to_error(mrb, mrb.exc_get(c"EOFError"), "end of file reached")
}

/// Returned as `Err`, so the bridge frame raises it only after the Rust
/// frame has unwound — unlike a direct `mrb_raise` long-jump.
pub(crate) fn argument_error(mrb: &Mrb, msg: &str) -> Error {
    to_error(mrb, mrb.exception_arg_error(), msg)
}

pub(crate) fn io_error(mrb: &Mrb, message: &str) -> Error {
    to_error(mrb, mrb.exc_get(c"IOError"), message)
}

/// The error for memory this gem asked for itself and did not get, worded as
/// mruby words its own.
pub(crate) fn no_memory_error(mrb: &Mrb) -> Error {
    to_error(mrb, mrb.exc_get(c"NoMemoryError"), "Out of memory")
}

/// The error for a value that holds itself where CRuby recurses into it.
pub(crate) fn system_stack_error(mrb: &Mrb) -> Error {
    to_error(
        mrb,
        mrb.exc_get(c"SystemStackError"),
        "stack level too deep",
    )
}

pub(crate) fn not_implemented(mrb: &Mrb, message: &str) -> Error {
    to_error(mrb, mrb.exception_not_imp_error(), message)
}

/// The error for `err` from reading or writing, `purpose`, a file this
/// guest opened: `EBADF` there means the file was not opened for it, an
/// `IOError`, as CRuby raises.
pub(crate) fn from_transfer(mrb: &Mrb, err: &io::Error, path: &str, purpose: &str) -> Error {
    if names(err, c"EBADF") {
        return io_error(mrb, &format!("not opened for {purpose}"));
    }
    from_io(mrb, err, path)
}

/// The code `err` names, by its WASI number or else by its kind.
fn code_of(err: &io::Error) -> Option<&'static Code> {
    let raw = err
        .raw_os_error()
        .map(|raw| if raw == WASI_NOTCAPABLE { 2 } else { raw });
    CODES
        .iter()
        .find(|code| raw.is_some() && code.wasi == raw)
        .or_else(|| {
            let name: &core::ffi::CStr = match err.kind() {
                io::ErrorKind::NotFound => c"ENOENT",
                io::ErrorKind::PermissionDenied => c"EACCES",
                io::ErrorKind::AlreadyExists => c"EEXIST",
                io::ErrorKind::IsADirectory => c"EISDIR",
                io::ErrorKind::NotADirectory => c"ENOTDIR",
                io::ErrorKind::DirectoryNotEmpty => c"ENOTEMPTY",
                io::ErrorKind::ReadOnlyFilesystem => c"EROFS",
                io::ErrorKind::InvalidInput => c"EINVAL",
                io::ErrorKind::Unsupported => c"ENOTSUP",
                _ => return None,
            };
            CODES.iter().find(|code| code.name == name)
        })
}

/// What a `wasi:io` stream's failure raises when it carries no error code:
/// its end as `Errno::EPIPE`, as CRuby's write to a closed peer raises, and
/// any other failure as an `IOError` with the host's description; it names
/// `call` when there is one, as CRuby's `send` names `send(2)`.
pub(crate) fn from_stream(mrb: &Mrb, err: StreamError, call: Option<&str>) -> Error {
    match err {
        StreamError::Closed => error_in(mrb, c"EPIPE", call),
        StreamError::LastOperationFailed(err) => io_error(mrb, &err.to_debug_string()),
    }
}

/// The `Errno` class `name` names, from `call` when there is one.
pub(crate) fn error_in(mrb: &Mrb, name: &core::ffi::CStr, call: Option<&str>) -> Error {
    match call {
        Some(call) => error_by_name(mrb, name, call),
        None => error_alone(mrb, name),
    }
}

/// The error for `err` from an operation on `path`, as the `Errno` class
/// the failure names, or an `IOError` for one no class names.
pub(crate) fn from_io(mrb: &Mrb, err: &io::Error, path: &str) -> Error {
    match code_of(err) {
        Some(code) => error_by_name(mrb, code.name, path),
        None if err.kind() == io::ErrorKind::OutOfMemory => no_memory_error(mrb),
        None => io_error(mrb, &format!("{err} - {path}")),
    }
}

/// The error for `err` from `call`, as `from_io` names it, or from a call
/// that names none, as CRuby's `IO#write` raises one.
pub(crate) fn from_io_in(mrb: &Mrb, err: &io::Error, call: Option<&str>) -> Error {
    match (call, code_of(err)) {
        (Some(call), _) => from_io(mrb, err, call),
        (None, Some(code)) => error_alone(mrb, code.name),
        (None, None) if err.kind() == io::ErrorKind::OutOfMemory => no_memory_error(mrb),
        (None, None) => io_error(mrb, &err.to_string()),
    }
}

/// Whether `err` names the `Errno` class `name`.
pub(crate) fn names(err: &io::Error, name: &core::ffi::CStr) -> bool {
    code_of(err).is_some_and(|code| code.name == name)
}

/// The `Errno` class `name` names, carrying `message` whole, as CRuby's
/// `raise e, message` re-raises one with a message of its own.
pub(crate) fn error_with_message(mrb: &Mrb, name: &core::ffi::CStr, message: &str) -> Error {
    to_error(mrb, errno_class_by_name(mrb, name), message)
}

/// The message the `Errno` class `name` carries, as `strerror` reads it.
fn strerror(name: &core::ffi::CStr) -> &'static str {
    CODES
        .iter()
        .find(|code| code.name == name)
        .map_or("unknown error", |code| code.message)
}

/// The `Errno` class `name` names, carrying its message alone, as CRuby
/// raises one for an IO that names no path.
pub(crate) fn error_alone(mrb: &Mrb, name: &core::ffi::CStr) -> Error {
    to_error(mrb, errno_class_by_name(mrb, name), strerror(name))
}

/// The message the `Errno` class `name` carries for an operation on `path`.
pub(crate) fn message_of(name: &core::ffi::CStr, path: &str) -> String {
    format!("{} - {path}", strerror(name))
}

/// The `Errno` class `name` names, from an operation on `path`.
pub(crate) fn error_by_name(mrb: &Mrb, name: &core::ffi::CStr, path: &str) -> Error {
    to_error(mrb, errno_class_by_name(mrb, name), &message_of(name, path))
}
