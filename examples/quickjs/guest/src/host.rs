//! The natives behind `console` and `fs`. Each one is a plain Rust std
//! call, which wasm32-wasip1 lowers to WASI preview1: the host captures
//! stdout and stderr per invocation, and a file is reached only through a
//! Mount.

use std::io::{self, Write};

use rquickjs::{Array, Ctx, Exception, IntoJs, Result, TypedArray, Value as JsValue};

use crate::convert::bytes_of;

/// `native.write(fd, text)`: `1` is stdout, anything else stderr.
pub(crate) fn write(fd: i32, text: String) {
    // A write the host refuses has no one to report to but the script's
    // own output, so it is dropped as a closed stream drops it.
    let _ = if fd == 1 {
        io::stdout().write_all(text.as_bytes())
    } else {
        io::stderr().write_all(text.as_bytes())
    };
}

/// `native.readFile(path, text)`: `[true, contents]`, the contents a
/// string when `text`, else a Uint8Array; or `[false, code, message]`.
pub(crate) fn read_file<'js>(ctx: Ctx<'js>, path: String, text: bool) -> Result<Array<'js>> {
    match std::fs::read(&path) {
        Ok(bytes) if text => {
            let contents = String::from_utf8_lossy(&bytes).into_owned();
            answer(&ctx, Ok(contents.into_js(&ctx)?))
        }
        Ok(bytes) => answer(
            &ctx,
            Ok(TypedArray::<u8>::new(ctx.clone(), bytes)?.into_value()),
        ),
        Err(err) => answer(&ctx, Err(err)),
    }
}

/// `native.writeFile(path, data)`: a string as UTF-8, or the bytes of a
/// Uint8Array or ArrayBuffer.
pub(crate) fn write_file<'js>(
    ctx: Ctx<'js>,
    path: String,
    data: JsValue<'js>,
) -> Result<Array<'js>> {
    let bytes = match data.as_string() {
        Some(text) => text.to_string()?.into_bytes(),
        None => bytes_of(&data).ok_or_else(|| {
            Exception::throw_type(&ctx, "data must be a string, Uint8Array, or ArrayBuffer")
        })?,
    };
    let written = std::fs::write(&path, bytes).map(|()| JsValue::new_undefined(ctx.clone()));
    answer(&ctx, written)
}

fn answer<'js>(ctx: &Ctx<'js>, result: io::Result<JsValue<'js>>) -> Result<Array<'js>> {
    let reply = Array::new(ctx.clone())?;
    match result {
        Ok(value) => {
            reply.set(0, true)?;
            reply.set(1, value)?;
        }
        Err(err) => {
            let (code, message) = errno(&err);
            reply.set(0, false)?;
            reply.set(1, code)?;
            reply.set(2, message)?;
        }
    }
    Ok(reply)
}

/// The errno name and its description, as Node spells a failed call. The
/// numbers are WASI preview1's, which wasi-libc reports.
fn errno(err: &io::Error) -> (&'static str, &'static str) {
    match err.raw_os_error() {
        Some(2) => ("EACCES", "permission denied"),
        Some(8) => ("EBADF", "bad file descriptor"),
        Some(20) => ("EEXIST", "file already exists"),
        Some(28) => ("EINVAL", "invalid argument"),
        Some(31) => ("EISDIR", "illegal operation on a directory"),
        Some(44) => ("ENOENT", "no such file or directory"),
        Some(51) => ("ENOSPC", "no space left on device"),
        Some(54) => ("ENOTDIR", "not a directory"),
        Some(63) => ("EPERM", "operation not permitted"),
        Some(69) => ("EROFS", "read-only file system"),
        _ => ("EIO", "i/o error"),
    }
}
