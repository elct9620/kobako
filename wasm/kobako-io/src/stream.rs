//! The read, seek, sync, and close half of `::IO`, which the standard input
//! and a file this guest opened answer: `#read`, `#gets`, `#readline`,
//! `#each_line`, `#readlines`, `#eof?`, `#seek`, `#rewind`, `#pos` /
//! `#tell`, `#pos=`, `#pread`, `#pwrite`, `#fsync`, `#fdatasync`,
//! `#advise`, `#close`, `#closed?`.
//!
//! A sync, a position, a positioned write, and an advice reach a captured
//! stream too, which answers as the pipe it is on Linux.
//!
//! Each reaches the descriptor through `std::fs::File` without taking it
//! over, so the descriptor stays the `IO`'s until `#close`. The host
//! keeps the position, so a seek here is a seek there. The guest has no
//! `Enumerator`, so `#each_line` without a block raises where CRuby would
//! answer one.

use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::mem::ManuallyDrop;
use std::os::fd::FromRawFd;

use beni::prelude::*;
use beni::scan_args::scan_args;
use beni::value::qnil;
use core::ffi::c_int;

use beni::{Error, IntoValue, Module, Mrb, RClass, RString, Symbol, Value};

use crate::convert::num2int;
use crate::file::fstat_of;
use crate::gc::{reserve, str_from_read};
use crate::io::{Stream, is_closed, open_fd_of, read_length_of, release, strbuf_length_of};
use crate::lines::{self, LineSource};
use crate::wasi::MAX_READ;
use crate::{descriptors, errno};

/// What a stream that may not be read from is refused with.
const READ_REFUSAL: &str =
    "kobako IO reads only from the standard input or a file this guest opened";

/// What a stream standing for a descriptor this guest may no longer reach is
/// refused with.
pub(crate) const REACH_REFUSAL: &str = "kobako IO reaches only fd 0 (stdin), fd 1 (stdout), fd 2 (stderr), or a file this guest opened";

/// The advices `#advise` takes, in the order wasi-libc numbers them.
const ADVICES: [&str; 6] = [
    "normal",
    "sequential",
    "random",
    "willneed",
    "dontneed",
    "noreuse",
];

/// The most bytes one read asks the host for.
const MAX_FILE_READ: usize = 4096;

pub(crate) fn init(mrb: &Mrb, io: RClass) -> Result<(), Error> {
    io.const_set(mrb, c"SEEK_SET", 0)?;
    io.const_set(mrb, c"SEEK_CUR", 1)?;
    io.const_set(mrb, c"SEEK_END", 2)?;
    io.define_method(mrb, c"read", beni::method!(io_read, -1))?;
    io.define_method(mrb, c"gets", beni::method!(io_gets, -1))?;
    io.define_method(mrb, c"readline", beni::method!(io_readline, -1))?;
    io.define_method(mrb, c"each_line", beni::method!(io_each_line, -1))?;
    io.define_method(mrb, c"readlines", beni::method!(io_readlines, -1))?;
    io.define_method(mrb, c"eof?", beni::method!(io_eof_p, 0))?;
    io.define_method(mrb, c"eof", beni::method!(io_eof_p, 0))?;
    io.define_method(mrb, c"seek", beni::method!(io_seek, -1))?;
    io.define_method(mrb, c"rewind", beni::method!(io_rewind, 0))?;
    io.define_method(mrb, c"pos", beni::method!(io_pos, 0))?;
    io.define_method(mrb, c"pos=", beni::method!(io_set_pos, 1))?;
    io.define_method(mrb, c"tell", beni::method!(io_pos, 0))?;
    io.define_method(mrb, c"pread", beni::method!(io_pread, -1))?;
    io.define_method(mrb, c"pwrite", beni::method!(io_pwrite, 2))?;
    io.define_method(mrb, c"fsync", beni::method!(io_fsync, 0))?;
    io.define_method(mrb, c"fdatasync", beni::method!(io_fdatasync, 0))?;
    io.define_method(mrb, c"advise", beni::method!(io_advise, -1))?;
    io.define_method(mrb, c"close", beni::method!(io_close, 0))?;
    io.define_method(mrb, c"closed?", beni::method!(io_closed_p, 0))?;
    Ok(())
}

/// The path a stream's errors name: a `File`'s own, or its descriptor.
pub(crate) fn label_of(mrb: &Mrb, self_: Value) -> String {
    Stream::state(mrb, self_)
        .and_then(|state| state.path)
        .unwrap_or_else(|| "IO".to_string())
}

/// Run `body` over the descriptor as a `std::fs::File` it does not own.
pub(crate) fn with_file<R>(
    fd: i32,
    body: impl FnOnce(&mut fs::File) -> io::Result<R>,
) -> io::Result<R> {
    // SAFETY: `fd` is a descriptor this guest holds open; `ManuallyDrop`
    // keeps the borrowed `File` from closing it.
    let mut file = ManuallyDrop::new(unsafe { fs::File::from_raw_fd(fd) });
    body(&mut file)
}

/// Read through `body` as `with_file` does, leaving the descriptor to read on
/// where it failed.
fn read_file<R>(fd: i32, body: impl FnOnce(&mut fs::File) -> io::Result<R>) -> io::Result<R> {
    with_file(fd, body).inspect_err(|_| clear_stream_error(fd))
}

/// Reads a file, making room for what the host writes before each read. A
/// buffer that grows between two reads takes the room the first one had.
struct ReservingReader<'a>(&'a mut fs::File);

impl Read for ReservingReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        reserve(buf.len().min(MAX_READ));
        self.0.read(buf)
    }
}

/// How many bytes `file` holds past its position, 0 for one with none.
fn bytes_left(file: &mut fs::File) -> usize {
    file.stream_position()
        .and_then(|at| Ok(file.metadata()?.len().saturating_sub(at)))
        .map_or(0, |left| usize::try_from(left).unwrap_or(usize::MAX))
}

/// Have the next read or write of `fd` reach the file anew after one failed,
/// as Linux's next `read(2)` or `write(2)` does. WASI 0.2 closes a stream for
/// good once it fails, and wasi-libc keeps the one it opened until the
/// position moves, so this moves it away and back. A descriptor with no
/// position has no other stream to open.
fn clear_stream_error(fd: i32) {
    let _no_position = with_file(fd, |file| {
        file.seek(SeekFrom::Current(1))?;
        file.seek(SeekFrom::Current(-1))
    });
}

/// Where `fd` reads or writes next, `None` for a descriptor with no position.
pub(crate) fn position(fd: i32) -> Option<u64> {
    with_file(fd, |file| file.stream_position()).ok()
}

/// Have the next write of `fd` reach the file anew, from `before`, where it
/// stood before the write that failed. wasi-libc moves a file opened to append
/// to its end before it writes, which Linux's `write(2)` does only for what
/// it wrote.
pub(crate) fn clear_write_error(fd: i32, before: Option<u64>) {
    clear_stream_error(fd);
    if let Some(before) = before {
        let _no_position = with_file(fd, |file| file.seek(SeekFrom::Start(before)));
    }
}

fn readable_fd_of(mrb: &Mrb, self_: Value) -> Result<i32, Error> {
    let fd = open_fd_of(mrb, self_, READ_REFUSAL)?;
    if descriptors::is_stdout_or_stderr(fd) {
        return Err(errno::io_error(mrb, "not opened for reading"));
    }
    Ok(fd)
}

/// Whether the stream stands for a directory opened as a `File`.
fn is_directory(mrb: &Mrb, self_: Value) -> bool {
    open_fd_of(mrb, self_, REACH_REFUSAL)
        .is_ok_and(|fd| fstat_of(fd).is_ok_and(|stat| stat.is_dir()))
}

/// The error a failed read raises: a stream not opened for reading names
/// that, and a directory, which has nothing to read, `EISDIR`, as CRuby's
/// `read(2)` does.
fn read_error(mrb: &Mrb, self_: Value, err: &io::Error) -> Error {
    let path = label_of(mrb, self_);
    if is_directory(mrb, self_) {
        return errno::error_by_name(mrb, c"EISDIR", &path);
    }
    errno::from_transfer(mrb, err, &path, "reading")
}

/// The error a failed seek or position raises, by its own name.
fn position_error(mrb: &Mrb, self_: Value, err: &io::Error) -> Error {
    errno::from_io(mrb, err, &label_of(mrb, self_))
}

/// `read` with no length reads to the end, "" at the end; with one, up
/// to that many bytes, `nil` at the end.
fn io_read(mrb: &Mrb, self_: Value, _args: &[Value]) -> Result<Value, Error> {
    let (length,) = scan_args::<(), (Option<Value>,), (), (), (), ()>(mrb)?.optional;
    let length = length
        .filter(|v| !v.is_nil())
        .map(|v| read_length_of(mrb, v))
        .transpose()?;
    let fd = readable_fd_of(mrb, self_)?;
    if length == Some(0) {
        crate::io::ensure_readable(mrb, fd)?;
    }
    let mut held = Stream::take_held(mrb, self_);
    if let Some(len) = length.filter(|len| held.len() >= *len) {
        Stream::hold(mrb, self_, held.split_off(len));
        return Ok(str_from_read(mrb, &held)?.as_value());
    }
    let bytes = read_file(fd, |file| match length {
        None => {
            // Room for the whole rest up front, so the buffer holds no more
            // than the file does.
            held.try_reserve_exact(bytes_left(file))?;
            ReservingReader(file).read_to_end(&mut held)?;
            Ok(held)
        }
        Some(len) => {
            // Room for the first chunk up front, so one read can answer a
            // length the file holds instead of a small probe and regrowth.
            held.reserve(len.min(MAX_FILE_READ));
            let rest = (len - held.len()) as u64;
            ReservingReader(file).take(rest).read_to_end(&mut held)?;
            Ok(held)
        }
    })
    .map_err(|err| read_error(mrb, self_, &err))?;
    if bytes.is_empty() && length.is_some_and(|len| len > 0) {
        return Ok(qnil().as_value());
    }
    Ok(str_from_read(mrb, &bytes)?.as_value())
}

/// A stream read line by line: what an earlier read held back first, then a
/// chunk at a time from its position. A read past the line is given back by
/// seeking, since the host keeps a file's position; a pipe cannot seek, so
/// the stream holds it. What a line is yielded to may close or reopen the
/// stream, so each chunk asks for its descriptor again.
pub(crate) struct FileLines {
    stream: Value,
}

impl LineSource for FileLines {
    fn read_chunk(
        &mut self,
        mrb: &Mrb,
        take: &mut dyn FnMut(&[u8]) -> usize,
    ) -> Result<bool, Error> {
        let fd = readable_fd_of(mrb, self.stream)?;
        let mut chunk = Stream::take_held(mrb, self.stream);
        if chunk.is_empty() {
            match read_chunk(fd).map_err(|err| read_error(mrb, self.stream, &err))? {
                Some(bytes) => chunk = bytes,
                None => return Ok(false),
            }
        }
        let taken = take(&chunk);
        give_back(mrb, fd, self.stream, chunk.split_off(taken))?;
        Ok(true)
    }

    fn ensure_readable(&self, mrb: &Mrb) -> Result<(), Error> {
        crate::io::ensure_readable(mrb, readable_fd_of(mrb, self.stream)?)
    }
}

/// The next chunk `fd` reads, `None` at the end.
fn read_chunk(fd: i32) -> io::Result<Option<Vec<u8>>> {
    read_file(fd, |file| {
        let mut buf = vec![0u8; MAX_FILE_READ];
        let read = ReservingReader(file).read(&mut buf)?;
        buf.truncate(read);
        Ok((read > 0).then_some(buf))
    })
}

/// Hand `rest` back for the next read of `stream`: a seek back over a file,
/// or held by the stream over a pipe, which has no position.
fn give_back(mrb: &Mrb, fd: i32, stream: Value, rest: Vec<u8>) -> Result<(), Error> {
    if rest.is_empty() {
        return Ok(());
    }
    match with_file(fd, |file| {
        file.seek(SeekFrom::Current(
            -i64::try_from(rest.len()).map_err(io::Error::other)?,
        ))
    }) {
        Ok(_) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotSeekable => {
            Stream::hold(mrb, stream, rest);
            Ok(())
        }
        Err(err) => Err(read_error(mrb, stream, &err)),
    }
}

impl FileLines {
    /// The lines `self_` reads, as every IO reads them.
    pub(crate) fn new(mrb: &Mrb, self_: Value) -> Result<Self, Error> {
        readable_fd_of(mrb, self_)?;
        Ok(FileLines { stream: self_ })
    }
}

fn io_gets(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    lines::gets(mrb, args, || FileLines::new(mrb, self_))
}

/// `readline(sep = $/, limit = nil, chomp: false)` answers as `gets` does,
/// raising `EOFError` at the end.
fn io_readline(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let line = io_gets(mrb, self_, args)?;
    if line.is_nil() {
        Err(errno::eof_error(mrb))
    } else {
        Ok(line)
    }
}

fn io_each_line(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    lines::each_line(mrb, self_, args, || FileLines::new(mrb, self_))
}

fn io_readlines(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    lines::readlines(mrb, args, || FileLines::new(mrb, self_))
}

/// Whether the position stands at the end; a stream not opened for reading
/// raises, as CRuby's `eof?` reads before it answers. A pipe has no
/// position, so it waits for bytes or its writer's close, holding what came,
/// as CRuby fills its buffer.
fn io_eof_p(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    let fd = readable_fd_of(mrb, self_)?;
    if Stream::holds_buffered(mrb, self_) {
        return Ok(false);
    }
    let at_end = read_file(fd, |file| {
        // A read of nothing asks the host only whether the file reads at all.
        let _read_nothing = file.read(&mut [])?;
        Ok(file.stream_position()? >= fstat_of(fd)?.size())
    });
    match at_end {
        Err(err) if err.kind() == io::ErrorKind::NotSeekable => {
            match read_chunk(fd).map_err(|err| read_error(mrb, self_, &err))? {
                Some(bytes) => {
                    Stream::hold(mrb, self_, bytes);
                    Ok(false)
                }
                None => Ok(true),
            }
        }
        at_end => at_end.map_err(|err| read_error(mrb, self_, &err)),
    }
}

fn io_seek(mrb: &Mrb, self_: Value, _args: &[Value]) -> Result<Value, Error> {
    let args = scan_args::<(i64,), (Option<Value>,), (), (), (), ()>(mrb)?;
    let (offset,) = args.required;
    let (whence,) = args.optional;
    let whence = match whence {
        Some(whence) => whence_of(mrb, whence)?,
        None => 0,
    };
    seek(mrb, self_, offset, whence)?;
    Ok(0.into_value(mrb))
}

/// `whence` as a number, `:SET`, `:CUR`, and `:END` read as the constants
/// they name, as CRuby's `interpret_seek_whence` reads them; any other value
/// reads as its `NUM2INT` does.
fn whence_of(mrb: &Mrb, whence: Value) -> Result<i64, Error> {
    if let Some(name) = Symbol::from_value(whence) {
        match name.name(mrb)?.as_str() {
            "SET" => return Ok(0),
            "CUR" => return Ok(1),
            "END" => return Ok(2),
            _ => {}
        }
    }
    num2int(mrb, whence).map(i64::from)
}

fn io_set_pos(mrb: &Mrb, self_: Value, offset: i64) -> Result<Value, Error> {
    seek(mrb, self_, offset, 0)?;
    Ok(offset.into_value(mrb))
}

/// A position before the start, or a `whence` no constant names, is
/// `EINVAL`, as `lseek(2)` answers it.
fn seek(mrb: &Mrb, self_: Value, offset: i64, whence: i64) -> Result<(), Error> {
    let fd = open_fd_of(mrb, self_, REACH_REFUSAL)?;
    let invalid = || errno::error_by_name(mrb, c"EINVAL", &label_of(mrb, self_));
    let to = match whence {
        0 => SeekFrom::Start(u64::try_from(offset).map_err(|_| invalid())?),
        1 => SeekFrom::Current(offset),
        2 => SeekFrom::End(offset),
        _ => return Err(invalid()),
    };
    with_file(fd, |file| file.seek(to)).map_err(|err| position_error(mrb, self_, &err))?;
    Ok(())
}

fn io_rewind(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let fd = open_fd_of(mrb, self_, REACH_REFUSAL)?;
    with_file(fd, |file| file.rewind()).map_err(|err| position_error(mrb, self_, &err))?;
    Ok(0.into_value(mrb))
}

fn io_pos(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    let fd = open_fd_of(mrb, self_, REACH_REFUSAL)?;
    let pos = with_file(fd, |file| file.stream_position())
        .map_err(|err| position_error(mrb, self_, &err))?;
    Ok(i64::try_from(pos).unwrap_or(i64::MAX).into_value(mrb))
}

/// The calls `std` keeps behind an unstable feature on this target.
#[cfg(target_os = "wasi")]
mod raw {
    use core::ffi::{c_int, c_void};

    unsafe extern "C" {
        pub(super) fn pread(fd: c_int, buf: *mut c_void, len: usize, offset: i64) -> isize;
        pub(super) fn pwrite(fd: c_int, buf: *const c_void, len: usize, offset: i64) -> isize;
        /// Answers the failure's number instead of setting `errno`.
        pub(super) fn posix_fadvise(fd: c_int, offset: i64, len: i64, advice: c_int) -> c_int;
    }
}

/// The same calls on the host target the guest crates' unit tests link
/// against, whose libc may lack `posix_fadvise`; an advice changes nothing
/// read, so taking none there answers alike.
#[cfg(not(target_os = "wasi"))]
mod raw {
    use core::ffi::{c_int, c_void};

    unsafe extern "C" {
        pub(super) fn pread(fd: c_int, buf: *mut c_void, len: usize, offset: i64) -> isize;
        pub(super) fn pwrite(fd: c_int, buf: *const c_void, len: usize, offset: i64) -> isize;
    }

    pub(super) unsafe fn posix_fadvise(
        _fd: c_int,
        _offset: i64,
        _len: i64,
        _advice: c_int,
    ) -> c_int {
        0
    }
}

/// `pread(maxlen, offset, outbuf)` reads at `offset` without moving the
/// position, raising `EOFError` where nothing is left, as CRuby does. It
/// reads a chunk at a time, so `maxlen` claims no memory the file does not
/// fill, and replaces what `outbuf` held with what it read, nothing at the
/// end included. A `maxlen` of 0 asks the file nothing.
fn io_pread(mrb: &Mrb, self_: Value, _args: &[Value]) -> Result<Value, Error> {
    let args = scan_args::<(Value, i64), (Option<Value>,), (), (), (), ()>(mrb)?;
    let (length, offset) = args.required;
    let (outbuf,) = args.optional;
    let outbuf = outbuf.filter(|value| !value.is_nil());
    if let Some(value) = outbuf {
        RString::from_value(value).ok_or_else(|| errno::type_error(mrb, value))?;
        value.check_frozen(mrb)?;
    }
    let length = strbuf_length_of(mrb, length)?;
    if length == 0 {
        return Ok(outbuf.unwrap_or_else(|| mrb.str_new_static(b"").as_value()));
    }
    let fd = readable_fd_of(mrb, self_)?;
    let mut bytes = Vec::with_capacity(length.min(MAX_FILE_READ));
    let mut chunk = [0u8; MAX_FILE_READ];
    while bytes.len() < length {
        let want = (length - bytes.len()).min(MAX_FILE_READ);
        let at = offset + i64::try_from(bytes.len()).expect("a wasm32 length fits an i64");
        reserve(want);
        // SAFETY: `chunk` holds `want` writable bytes for the call.
        let read = unsafe { raw::pread(fd, chunk.as_mut_ptr().cast(), want, at) };
        let Ok(read) = usize::try_from(read) else {
            return Err(read_error(mrb, self_, &io::Error::last_os_error()));
        };
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..read]);
    }
    let read = str_from_read(mrb, &bytes)?.as_value();
    if let Some(outbuf) = outbuf {
        outbuf.funcall::<_, _, Value>(mrb, c"replace", [read])?;
    }
    if bytes.is_empty() {
        return Err(crate::errno::eof_error(mrb));
    }
    Ok(outbuf.unwrap_or(read))
}

/// `pwrite(string, offset)` writes at `offset` without moving the position,
/// answering how many bytes one call took, as CRuby does.
fn io_pwrite(mrb: &Mrb, self_: Value, data: Value, offset: i64) -> Result<Value, Error> {
    let data = crate::convert::obj_as_string(mrb, data)?;
    let fd = open_fd_of(mrb, self_, REACH_REFUSAL)?;
    // SAFETY: the slice is consumed before the next mruby call.
    let bytes = unsafe { data.as_slice(mrb) };
    // SAFETY: `bytes` is a live buffer the call only reads.
    let written = unsafe { raw::pwrite(fd, bytes.as_ptr().cast(), bytes.len(), offset) };
    if written < 0 {
        let err = io::Error::last_os_error();
        return Err(errno::from_transfer(
            mrb,
            &err,
            &label_of(mrb, self_),
            "writing",
        ));
    }
    Ok(written.into_value(mrb))
}

fn sync(mrb: &Mrb, self_: Value, data_only: bool) -> Result<Value, Error> {
    let fd = open_fd_of(mrb, self_, REACH_REFUSAL)?;
    with_file(fd, |file| {
        if data_only {
            file.sync_data()
        } else {
            file.sync_all()
        }
    })
    .map_err(|err| errno::from_io(mrb, &err, &label_of(mrb, self_)))?;
    Ok(0.into_value(mrb))
}

fn io_fsync(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    sync(mrb, self_, false)
}

fn io_fdatasync(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    sync(mrb, self_, true)
}

/// The `posix_fadvise` advice `advice` names, as CRuby checks it before any
/// call: one that is no Symbol raises `TypeError`, and an unknown one
/// `NotImplementedError`.
pub(crate) fn advice_of(mrb: &Mrb, advice: Value) -> Result<c_int, Error> {
    let symbol = Symbol::from_value(advice).ok_or_else(|| {
        crate::errno::to_error(mrb, mrb.exception_type_error(), "advice must be a Symbol")
    })?;
    let name = symbol.name(mrb)?;
    ADVICES
        .iter()
        .zip(0..)
        .find_map(|(advice, number)| (*advice == name).then_some(number))
        .ok_or_else(|| errno::not_implemented(mrb, &format!("Unsupported advice: :{name}")))
}

/// `advise(advice, offset = 0, len = 0)` checks the advice as CRuby does
/// before it reaches the stream, and answers `nil`.
fn io_advise(mrb: &Mrb, self_: Value, _args: &[Value]) -> Result<Value, Error> {
    // A `nil` offset or length is 0, as CRuby reads one.
    let args =
        scan_args::<(Value,), (Option<Option<i64>>, Option<Option<i64>>), (), (), (), ()>(mrb)?;
    let (advice,) = args.required;
    let (offset, len) = (args.optional.0.flatten(), args.optional.1.flatten());
    let advice = advice_of(mrb, advice)?;
    let fd = open_fd_of(mrb, self_, REACH_REFUSAL)?;
    // SAFETY: `fd` is a descriptor this guest may reach; the call only reads
    // its arguments.
    let code = unsafe { raw::posix_fadvise(fd, offset.unwrap_or(0), len.unwrap_or(0), advice) };
    if code != 0 {
        let err = io::Error::from_raw_os_error(code);
        return Err(errno::from_io(mrb, &err, &label_of(mrb, self_)));
    }
    Ok(qnil().as_value())
}

/// Closing a file this guest opened releases its descriptor, raising what
/// the Filesystem reported if releasing it failed; closing one already
/// closed, or a copy whose descriptor another closed, only marks it
/// closed, as CRuby's close answers `nil`. A standard stream only marks
/// its IO closed and keeps its descriptor, as CRuby's
/// `fptr_finalize_flush` keeps 0 to 2, so no later file takes its number.
fn io_close(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    if let Some(fd) = release(mrb, self_) {
        fd.close()
            .map_err(|err| errno::from_io(mrb, &err, &label_of(mrb, self_)))?;
    }
    Ok(qnil().as_value())
}

fn io_closed_p(mrb: &Mrb, self_: Value) -> bool {
    is_closed(mrb, self_)
}
