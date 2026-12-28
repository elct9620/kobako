//! `::File < IO`: the files beneath the paths a Host App mounted.
//!
//! A path resolves through wasi-libc against the preopened directories
//! the host presents, one per Mount, and the host decides what each open
//! may do. With no Mount at all there is nothing to open, so
//! every call that touches a path raises `NotImplementedError`, as CRuby
//! does for a call its platform lacks. The path helpers (`join`,
//! `basename`, `dirname`, `extname`) touch nothing and always answer.

use core::ffi::{c_char, c_int};
use std::ffi::CString;
use std::fs;
use std::io;
use std::os::fd::{FromRawFd, OwnedFd};

use beni::prelude::*;
use beni::scan_args::scan_args;
use beni::value::qnil;
use beni::{Error, IntoValue, Mrb, Object, RArray, RClass, RString, Value};

use crate::convert::{LiveElements, check_funcall, string_value_of};
use crate::descriptors::SharedFd;
use crate::errno::argument_error;
use crate::gc::{is_out_of_descriptors, retry_after_gc};
use crate::io::{Stream, close_after, required_block};
use crate::stream::FileLines;
use crate::{errno, lines};

pub(crate) mod mode;
mod stat;

use stat::Stat;
pub(crate) use stat::fstat_of;

/// What a `File` standing for a descriptor this guest may no longer reach is
/// refused with.
const REACH_REFUSAL: &str = "kobako File reaches only a file this guest opened";

pub(crate) fn init(mrb: &Mrb, io: RClass) -> Result<(), Error> {
    use beni::Module;

    let file = mrb.define_class(c"File", io)?;
    file.const_set(mrb, c"SEPARATOR", mrb.str_new_static(b"/").as_value())?;
    mode::define_constants(mrb, file, io)?;
    file.define_method(mrb, c"initialize", beni::method!(file_initialize, -1))?;
    file.define_method(mrb, c"path", beni::method!(file_path, 0))?;
    file.define_method(mrb, c"size", beni::method!(file_size, 0))?;
    file.define_method(mrb, c"truncate", beni::method!(file_truncate, 1))?;
    file.define_singleton_method(mrb, c"truncate", beni::method!(file_s_truncate, 2))?;

    file.define_singleton_method(mrb, c"read", beni::method!(file_s_read, 1))?;
    file.define_singleton_method(mrb, c"readlines", beni::method!(file_s_readlines, -1))?;
    file.define_singleton_method(mrb, c"foreach", beni::method!(file_s_foreach, -1))?;
    file.define_singleton_method(mrb, c"write", beni::method!(file_s_write, 2))?;
    file.define_singleton_method(mrb, c"exist?", beni::method!(file_s_exist_p, 1))?;
    file.define_singleton_method(mrb, c"file?", beni::method!(file_s_file_p, 1))?;
    file.define_singleton_method(mrb, c"directory?", beni::method!(file_s_directory_p, 1))?;
    file.define_singleton_method(mrb, c"size", beni::method!(file_s_size, 1))?;
    file.define_singleton_method(mrb, c"delete", beni::method!(file_s_delete, -1))?;
    file.define_singleton_method(mrb, c"unlink", beni::method!(file_s_delete, -1))?;
    file.define_singleton_method(mrb, c"rename", beni::method!(file_s_rename, 2))?;
    file.define_singleton_method(mrb, c"join", beni::method!(file_s_join, -1))?;
    file.define_singleton_method(mrb, c"basename", beni::method!(file_s_basename, -1))?;
    file.define_singleton_method(mrb, c"dirname", beni::method!(file_s_dirname, 1))?;
    file.define_singleton_method(mrb, c"extname", beni::method!(file_s_extname, 1))?;
    stat::init(mrb, file)
}

/// Whether the host presents any mounted directory: every Mount is reached
/// through the preopen covering `/`, which wasi-libc reads from whichever WASI
/// version it is built for.
#[cfg(target_os = "wasi")]
fn is_mounted() -> bool {
    use core::ffi::{c_char, c_int};

    unsafe extern "C" {
        /// wasi-libc's lookup of the preopen covering an absolute path,
        /// answering its descriptor, or -1 when none covers it.
        fn __wasilibc_find_abspath(
            abspath: *const c_char,
            abs_prefix: *mut *const c_char,
            relative_path: *mut *const c_char,
        ) -> c_int;
    }
    let mut prefix = core::ptr::null();
    let mut relative = core::ptr::null();
    // SAFETY: the path is a NUL-terminated literal, and wasi-libc writes only
    // through the two out-pointers, each a valid local.
    unsafe { __wasilibc_find_abspath(c"/".as_ptr(), &mut prefix, &mut relative) != -1 }
}

#[cfg(not(target_os = "wasi"))]
fn is_mounted() -> bool {
    true
}

pub(crate) fn require_mount(mrb: &Mrb, call: &str) -> Result<(), Error> {
    if is_mounted() {
        return Ok(());
    }
    Err(errno::not_implemented(
        mrb,
        &format!("{call} is unimplemented: this Sandbox mounts no filesystem"),
    ))
}

/// A path a call hands the host, as `path_text` reads it, raising what
/// `reachable` refuses.
pub(crate) fn path_arg(mrb: &Mrb, value: Value) -> Result<String, Error> {
    let path = path_text(mrb, value)?;
    reachable(&path).map_err(|err| errno::from_io(mrb, &err, &path))?;
    Ok(path)
}

/// `path` as the host may be asked about it. An empty one names no entry,
/// as Linux's `getname` refuses one, since wasi-libc would take it for the
/// working directory.
pub(crate) fn reachable(path: &str) -> io::Result<&str> {
    if path.is_empty() {
        Err(io::ErrorKind::NotFound.into())
    } else {
        Ok(path)
    }
}

/// A path as a String names it. One holding a NUL raises `ArgumentError`,
/// as CRuby refuses one for every path call. One whose bytes are no valid
/// UTF-8 names nothing WASI can reach, so it fails as the engine would
/// answer it.
pub(crate) fn path_text(mrb: &Mrb, value: Value) -> Result<String, Error> {
    String::from_utf8(path_bytes_of(mrb, value)?).map_err(|err| {
        let path = String::from_utf8_lossy(err.as_bytes());
        errno::error_by_name(mrb, c"EILSEQ", &path)
    })
}

/// `path`, which `path_arg` answered, as the C string a libc call takes.
pub(crate) fn to_c_path(path: &str) -> CString {
    CString::new(path).expect("path_arg refuses a path holding a NUL")
}

unsafe extern "C" {
    /// wasi-libc `open(2)`, which hands the host every flag a mode asks
    /// for, as `std::fs::OpenOptions` refuses a create without a write.
    fn open(path: *const c_char, flags: c_int, ...) -> c_int;

    /// wasi-libc `ftruncate(2)` and `truncate(2)`, which refuse a negative
    /// length as Linux does rather than taking it as a huge one.
    fn ftruncate(fd: c_int, length: i64) -> c_int;
    fn truncate(path: *const c_char, length: i64) -> c_int;
}

/// The permission is read as CRuby reads it, then left unused, as
/// `wasi:filesystem` makes a file with none of its own.
fn file_initialize(mrb: &Mrb, self_: Value, _args: &[Value]) -> Result<(), Error> {
    require_mount(mrb, "File.open")?;
    let args = scan_args::<(Value,), (Option<Value>, Option<Value>), (), (), (), ()>(mrb)?;
    let (path,) = args.required;
    let (mode, perm) = args.optional;
    let path = path_arg(mrb, path)?;
    let flags = mode::open_flags(mrb, mode, &path)?;
    if let Some(perm) = perm.filter(|perm| !perm.is_nil()) {
        crate::convert::to_int(mrb, perm)?;
    }
    let c_path = to_c_path(&path);
    let fd = retry_after_gc(mrb, is_out_of_descriptors, || {
        // SAFETY: `c_path` is NUL-terminated and outlives the call.
        match unsafe { open(c_path.as_ptr(), flags) } {
            ..0 => Err(io::Error::last_os_error()),
            // SAFETY: `open` just handed out `fd`, owned by no one else.
            fd => Ok(unsafe { OwnedFd::from_raw_fd(fd) }),
        }
    })
    .map_err(|err| errno::from_io(mrb, &err, &path))?;
    crate::io::point_at(mrb, self_, SharedFd::new(fd), Some(flags), Some(path));
    Ok(())
}

fn file_path(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    Ok(
        match Stream::state(mrb, self_).and_then(|state| state.path) {
            Some(path) => mrb.str_new(path.as_bytes())?.as_value(),
            None => qnil().as_value(),
        },
    )
}

fn file_size(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let fd = crate::io::open_fd_of(mrb, self_, REACH_REFUSAL)?;
    let len = stat::fstat_of(fd)
        .map_err(|err| errno::from_io(mrb, &err, &crate::stream::label_of(mrb, self_)))?
        .size();
    Ok(i64::try_from(len).unwrap_or(i64::MAX).into_value(mrb))
}

fn file_truncate(mrb: &Mrb, self_: Value, length: i64) -> Result<Value, Error> {
    let fd = crate::io::open_fd_of(mrb, self_, REACH_REFUSAL)?;
    crate::io::ensure_writable(mrb, self_, fd)?;
    // SAFETY: `fd` is a file this guest opened; the call takes no buffer.
    if unsafe { ftruncate(fd, length) } != 0 {
        let err = io::Error::last_os_error();
        let label = crate::stream::label_of(mrb, self_);
        return Err(errno::from_transfer(mrb, &err, &label, "writing"));
    }
    Ok(0.into_value(mrb))
}

fn file_s_truncate(mrb: &Mrb, _self: Value, path: Value, length: i64) -> Result<Value, Error> {
    require_mount(mrb, "File.truncate")?;
    let path = path_arg(mrb, path)?;
    // `truncate(2)` refuses a negative length before it looks up the path.
    if length < 0 {
        return Err(errno::error_by_name(mrb, c"EINVAL", &path));
    }
    let c_path = to_c_path(&path);
    // WASI 0.2 sets a file's size through a descriptor, so this opens one.
    retry_after_gc(mrb, is_out_of_descriptors, || {
        // SAFETY: `c_path` is NUL-terminated and outlives the call.
        match unsafe { truncate(c_path.as_ptr(), length) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    })
    .map_err(|err| errno::from_io(mrb, &err, &path))?;
    Ok(0.into_value(mrb))
}

/// The whole of the file `path` names, closed before it answers, so a close its
/// Filesystem refuses raises, as CRuby's `rb_io_s_read` ensures.
fn file_s_read(mrb: &Mrb, file: Value, path: Value) -> Result<Value, Error> {
    require_mount(mrb, "File.read")?;
    with_opened(mrb, file, path, |opened| opened.funcall(mrb, c"read", ()))
}

/// `readlines(name, sep = $/, limit = nil, chomp: false)`: every line of the
/// file `name` opens for reading, as CRuby's `IO.readlines`.
fn file_s_readlines(mrb: &Mrb, file: Value, args: &[Value]) -> Result<Value, Error> {
    let (path, rest) = path_and_line_args(mrb, "File.readlines", args)?;
    with_opened(mrb, file, path, |opened| {
        lines::readlines(mrb, rest, || FileLines::new(mrb, opened))
    })
}

/// `foreach(name, sep = $/, limit = nil, chomp: false) { |line| }`: each line
/// of the file `name` opens, yielded in turn, as CRuby's `IO.foreach`; with
/// no `Enumerator`, a call without a block raises.
fn file_s_foreach(mrb: &Mrb, file: Value, args: &[Value]) -> Result<Value, Error> {
    required_block(mrb, "File.foreach")?;
    let (path, rest) = path_and_line_args(mrb, "File.foreach", args)?;
    with_opened(mrb, file, path, |opened| {
        lines::each_line(mrb, opened, rest, || FileLines::new(mrb, opened))
    })?;
    Ok(qnil().as_value())
}

/// The path a class-level line reader opens, and the line arguments after it.
fn path_and_line_args<'a>(
    mrb: &Mrb,
    call: &str,
    args: &'a [Value],
) -> Result<(Value, &'a [Value]), Error> {
    args.split_first()
        .map(|(path, rest)| (*path, rest))
        .ok_or_else(|| argument_error(mrb, &format!("{call} needs a path")))
}

/// `read` over the file `path` opens for reading, closed again however `read`
/// ends, as CRuby's `rb_io_s_readlines` ensures.
fn with_opened(
    mrb: &Mrb,
    file: Value,
    path: Value,
    read: impl FnOnce(Value) -> Result<Value, Error>,
) -> Result<Value, Error> {
    close_after(mrb, file.funcall(mrb, c"new", [path])?, read)
}

/// `data` written over the file `path` names, closed before it answers how many
/// bytes it wrote, so a close its Filesystem refuses raises, as CRuby's
/// `rb_io_s_write` ensures.
fn file_s_write(mrb: &Mrb, file: Value, path: Value, data: Value) -> Result<Value, Error> {
    require_mount(mrb, "File.write")?;
    let mode = mrb.str_new_static(b"w").as_value();
    close_after(mrb, file.funcall(mrb, c"new", [path, mode])?, |opened| {
        opened.funcall(mrb, c"write", [data])
    })
}

/// What the entry `path` names reports, none where nothing answers, for a
/// predicate that answers false rather than raise.
pub(crate) fn stat_or_none(mrb: &Mrb, call: &str, path: Value) -> Result<Option<Stat>, Error> {
    require_mount(mrb, call)?;
    let path = path_text(mrb, path)?;
    Ok(reachable(&path).and_then(stat::stat_of).ok())
}

fn file_s_exist_p(mrb: &Mrb, _self: Value, path: Value) -> Result<bool, Error> {
    Ok(stat_or_none(mrb, "File.exist?", path)?.is_some())
}

fn file_s_file_p(mrb: &Mrb, _self: Value, path: Value) -> Result<bool, Error> {
    Ok(stat_or_none(mrb, "File.file?", path)?.is_some_and(Stat::is_file))
}

fn file_s_directory_p(mrb: &Mrb, _self: Value, path: Value) -> Result<bool, Error> {
    Ok(stat_or_none(mrb, "File.directory?", path)?.is_some_and(Stat::is_dir))
}

fn file_s_size(mrb: &Mrb, _self: Value, path: Value) -> Result<Value, Error> {
    require_mount(mrb, "File.size")?;
    let path = path_arg(mrb, path)?;
    let len = stat::stat_of(&path)
        .map_err(|err| errno::from_io(mrb, &err, &path))?
        .size();
    Ok(i64::try_from(len).unwrap_or(i64::MAX).into_value(mrb))
}

fn file_s_delete(mrb: &Mrb, _self: Value, args: &[Value]) -> Result<Value, Error> {
    require_mount(mrb, "File.delete")?;
    for &path in args {
        let path = path_arg(mrb, path)?;
        fs::remove_file(&path).map_err(|err| errno::from_io(mrb, &err, &path))?;
    }
    Ok(i64::try_from(args.len())
        .unwrap_or(i64::MAX)
        .into_value(mrb))
}

fn file_s_rename(mrb: &Mrb, _self: Value, from: Value, to: Value) -> Result<Value, Error> {
    require_mount(mrb, "File.rename")?;
    let (from, to) = (path_arg(mrb, from)?, path_arg(mrb, to)?);
    fs::rename(&from, &to).map_err(|err| errno::from_io(mrb, &err, &format!("({from}, {to})")))?;
    Ok(0.into_value(mrb))
}

/// The bytes of the path `value` names, a String or what its `to_path`, else
/// its `to_str`, answers, as CRuby's `rb_get_path` reads one. One holding a
/// NUL raises `ArgumentError`, and any other byte is taken as it stands, as
/// CRuby's `check_path_encoding` refuses only an encoding with no ASCII, so a
/// helper that touches nothing reads any path.
fn path_bytes_of(mrb: &Mrb, value: Value) -> Result<Vec<u8>, Error> {
    let path = match RString::from_value(value) {
        Some(path) => path,
        None => match check_funcall(mrb, value, c"to_path")? {
            Some(path) => string_value_of(mrb, path)?,
            None => string_value_of(mrb, value)?,
        },
    };
    Ok(path.to_c_string(mrb)?.into_bytes())
}

/// `File.join(*parts)`, an Array among them joined in its place, as CRuby's
/// `rb_file_join` does: a part leading with `/` replaces the separators the
/// joined path ends in, and one without is set after a single `/` unless
/// the path already ends in one.
fn file_s_join(mrb: &Mrb, _self: Value, args: &[Value]) -> Result<Value, Error> {
    let mut joined = JoinedPath::default();
    for &part in args {
        joined.push(&join_part(mrb, part)?);
    }
    Ok(mrb.str_new(&joined.bytes().unwrap_or_default())?.as_value())
}

/// The path of `part`, an Array's elements joined in turn. The Arrays being
/// joined are held here rather than on the guest's stack, so no depth of
/// nesting uses it up.
fn join_part(mrb: &Mrb, part: Value) -> Result<Vec<u8>, Error> {
    struct Frame<'a> {
        id: i64,
        elements: LiveElements<'a>,
        joined: JoinedPath,
    }
    let mut frames: Vec<Frame> = Vec::new();
    let mut next = Some(part);
    loop {
        let path = match next {
            Some(part) => match RArray::from_value(part) {
                Some(nested) => {
                    let id = part.object_id();
                    if frames.iter().any(|outer| outer.id == id) {
                        return Err(argument_error(mrb, "recursive array"));
                    }
                    frames.push(Frame {
                        id,
                        elements: LiveElements::new(mrb, nested),
                        joined: JoinedPath::default(),
                    });
                    None
                }
                None => Some(path_bytes_of(mrb, part)?),
            },
            None => frames
                .pop()
                .map(|frame| frame.joined.bytes().unwrap_or_default()),
        };
        match (frames.last_mut(), path) {
            (None, path) => return Ok(path.unwrap_or_default()),
            (Some(frame), Some(path)) => frame.joined.push(&path),
            (Some(_), None) => {}
        }
        next = frames.last_mut().and_then(|frame| frame.elements.next());
    }
}

/// A path joined part by part, `None` until its first.
#[derive(Default)]
struct JoinedPath(Option<Vec<u8>>);

impl JoinedPath {
    fn push(&mut self, part: &[u8]) {
        let Some(joined) = &mut self.0 else {
            self.0 = Some(part.to_vec());
            return;
        };
        let tail = trimmed_path_of(joined).len();
        if part.first() == Some(&b'/') {
            joined.truncate(tail);
        } else if tail == joined.len() {
            joined.push(b'/');
        }
        joined.extend_from_slice(part);
    }

    fn bytes(self) -> Option<Vec<u8>> {
        self.0
    }
}

/// `path` without the separators it ends in, as CRuby's `chompdirsep` finds
/// where they start.
fn trimmed_path_of(path: &[u8]) -> &[u8] {
    let separators = path.iter().rev().take_while(|b| **b == b'/').count();
    &path[..path.len() - separators]
}

/// The last component, trailing separators dropped; `/` for the root.
fn last_component_of(path: &[u8]) -> &[u8] {
    let trimmed = trimmed_path_of(path);
    if trimmed.is_empty() {
        return if path.is_empty() { b"" } else { b"/" };
    }
    trimmed.rsplit(|b| *b == b'/').next().unwrap_or(trimmed)
}

/// Where a base's extension starts, as CRuby's `ruby_enc_find_extname` reads
/// it: its leading dots skipped, then its last dot, a dot at the end naming
/// `.` alone.
fn extname_start_of(base: &[u8]) -> Option<usize> {
    let leading = base.iter().take_while(|b| **b == b'.').count();
    base[leading..]
        .iter()
        .rposition(|b| *b == b'.')
        .map(|dot| leading + dot)
}

fn file_s_basename(mrb: &Mrb, _self: Value, _args: &[Value]) -> Result<Value, Error> {
    let args = scan_args::<(Value,), (Option<Value>,), (), (), (), ()>(mrb)?;
    let path = path_bytes_of(mrb, args.required.0)?;
    let mut base = last_component_of(&path).to_vec();
    if let Some(suffix) = args.optional.0 {
        let suffix = path_bytes_of(mrb, suffix)?;
        if suffix == b".*" {
            if let Some(dot) = extname_start_of(&base) {
                base.truncate(dot);
            }
        } else if base.len() > suffix.len() && base.ends_with(&suffix) {
            base.truncate(base.len() - suffix.len());
        }
    }
    Ok(mrb.str_new(&base)?.as_value())
}

/// The path above the last component, the separators it starts with read as
/// one, as `rb_file_dirname` reads them.
fn file_s_dirname(mrb: &Mrb, _self: Value, path: Value) -> Result<Value, Error> {
    let path = path_bytes_of(mrb, path)?;
    let extra = path.iter().take_while(|b| **b == b'/').count().max(1) - 1;
    let path = &path[extra..];
    let trimmed = trimmed_path_of(path);
    let dir: &[u8] = match trimmed.iter().rposition(|b| *b == b'/') {
        Some(0) => b"/",
        Some(at) => trimmed_path_of(&trimmed[..at]),
        None if path.first() == Some(&b'/') => b"/",
        None => b".",
    };
    Ok(mrb.str_new(dir)?.as_value())
}

fn file_s_extname(mrb: &Mrb, _self: Value, path: Value) -> Result<Value, Error> {
    let path = path_bytes_of(mrb, path)?;
    let base = last_component_of(&path);
    let ext = extname_start_of(base).map_or(&b""[..], |dot| &base[dot..]);
    Ok(mrb.str_new(ext)?.as_value())
}
