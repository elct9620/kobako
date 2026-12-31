//! Top-level `::IO` class — the write surface backing `$stdout` /
//! `$stderr` (and indirectly the Kernel delegators in
//! `crate::kernel_ext`) and the files a guest opens through `File`.
//!
//! ## Shape vs. mruby-io
//!
//! Drop-in subset of `mrbgems/mruby-io`'s `IO` class: same constructor
//! signature (`IO.new(fd, mode = nil)`), and CRuby's write-path surface
//! (`#write`, `#fileno`, `#print`, `#puts`, `#printf`, `#putc`, `#<<`,
//! `#tty?` / `#isatty`, `#sync` / `#sync=`, `#flush`, `#to_i`).
//! The whole surface is registered as `beni` bridge methods, so the gem
//! ships no Ruby boot source and needs no mrbc pipeline.
//! Composite methods route their output through `self.write(...)`
//! funcalls, so a subclass overriding `#write` redirects them all.
//! Per-argument loops bracket each iteration in an arena scope: a C
//! frame does not restore the GC arena as the VM does each instruction,
//! so without the scope a long argument list would accumulate arena slots
//! until overflow.
//!
//! ## Scope restriction
//!
//! Only the standard input, `fd == 1` (stdout), `fd == 2` (stderr), and the
//! files this guest opened (`crate::descriptors`) are accepted at
//! construction. A captured one takes only the String `"w"` as its `mode`,
//! and the standard input's or a file's mode is read as `File.open` reads
//! it; anything else raises at construction.
//! Without a mode, either takes the access its descriptor holds.
//! Reading, seeking, and closing live in `crate::stream`.

use std::cell::RefCell;
use std::os::fd::AsRawFd;
use std::time::Duration;

use beni::prelude::*;
use beni::scan_args::scan_args;
use beni::value::qnil;
use beni::{
    Error, ExceptionClass, Integer, IntoValue, Module, Mrb, Proc, RArray, RClass, RHash, RString,
    RTypedData, Symbol, TryConvert, TypedData, Value,
};

use crate::convert::{LiveElements, check_array_type, num2int, obj_as_string, to_int};
use crate::descriptors::SharedFd;
use crate::errno::argument_error;
use crate::gc::in_arena_scope;
use crate::{descriptors, errno};

/// What an `IO` stands for, kept in its payload: a script reaches every
/// instance variable, and the descriptor reaches a syscall.
#[derive(Clone)]
#[beni::wrap(class = "IO", name = "Kobako::IO")]
pub(crate) struct Stream(RefCell<State>);

#[derive(Clone)]
pub(crate) struct State {
    /// `None` once `close` released it.
    pub fd: Option<SharedFd>,
    /// The wasi-libc flags of the mode it was opened or wrapped with, which
    /// may ask less than its descriptor allows. `None` for one wrapped with
    /// no mode, which goes by its descriptor.
    pub mode: Option<core::ffi::c_int>,
    /// Where a `File` was opened, which its errors name.
    pub path: Option<String>,
    pub sync: bool,
    /// What a read took past what it answered from a descriptor that cannot
    /// seek back, kept for the next read, as CRuby's `rbuf` is.
    pub rbuf: Vec<u8>,
}

impl Stream {
    /// A copy of `value`'s state, or `None` for a value carrying none.
    pub(crate) fn state(mrb: &Mrb, value: Value) -> Option<State> {
        <&Stream>::try_convert(value, mrb)
            .ok()
            .map(|stream| stream.0.borrow().clone())
    }

    /// Whether `value` holds bytes a read took past what it answered, which
    /// the next read answers before the descriptor is asked.
    pub(crate) fn holds_buffered(mrb: &Mrb, value: Value) -> bool {
        <&Stream>::try_convert(value, mrb).is_ok_and(|stream| !stream.0.borrow().rbuf.is_empty())
    }

    /// The mode `value` was opened with, as `State::mode` holds it.
    fn mode(mrb: &Mrb, value: Value) -> Option<core::ffi::c_int> {
        <&Stream>::try_convert(value, mrb)
            .ok()
            .and_then(|stream| stream.0.borrow().mode)
    }

    fn update(mrb: &Mrb, value: Value, change: impl FnOnce(&mut State)) {
        if let Ok(stream) = <&Stream>::try_convert(value, mrb) {
            change(&mut stream.0.borrow_mut());
        }
    }

    /// Takes what `value` holds from an earlier read.
    pub(crate) fn take_held(mrb: &Mrb, value: Value) -> Vec<u8> {
        let mut bytes = Vec::new();
        Self::update(mrb, value, |state| bytes = std::mem::take(&mut state.rbuf));
        bytes
    }

    /// Holds `bytes` in front of what `value` already holds, for the next read.
    pub(crate) fn hold(mrb: &Mrb, value: Value, mut bytes: Vec<u8>) {
        Self::update(mrb, value, |state| {
            bytes.append(&mut state.rbuf);
            state.rbuf = bytes;
        });
    }
}

/// Points `self_` at `fd`, held to `mode`, and at `path` when one is given.
pub(crate) fn point_at(
    mrb: &Mrb,
    self_: Value,
    fd: SharedFd,
    mode: Option<core::ffi::c_int>,
    path: Option<String>,
) {
    Stream::update(mrb, self_, |state| {
        state.fd = Some(fd);
        state.mode = mode;
        if path.is_some() {
            state.path = path;
        }
    });
}

/// `IO.new` and `File.new` wrap a stream standing for no descriptor
/// before `initialize` points it, since a class whose instances carry
/// Rust data has no allocator of its own.
fn io_s_new(mrb: &Mrb, class: RClass, args: &[Value]) -> Result<Value, Error> {
    let stream = Stream(RefCell::new(State {
        fd: None,
        mode: None,
        path: None,
        sync: false,
        rbuf: Vec::new(),
    }));
    let stream = mrb.wrap_as(stream, class).as_value();
    stream.funcall::<_, _, Value>(mrb, c"initialize", args)?;
    Ok(stream)
}

/// `open(*args) { |io| }` makes what the class's `new` makes from `args`; with
/// a block it yields that and closes it however the block ends, answering the
/// block's value, as CRuby's `rb_io_s_open` does for every IO class.
fn io_s_open(mrb: &Mrb, self_: RClass, args: &[Value]) -> Result<Value, Error> {
    let block = current_block(mrb)?;
    let io = self_.as_value().funcall::<_, _, Value>(mrb, c"new", args)?;
    match block {
        Some(block) => yield_and_close(mrb, io, block),
        None => Ok(io),
    }
}

/// Yield `io` to `block` and close it however the block ends, answering the
/// block's value, as `rb_ensure` closes it around `rb_yield`.
pub(crate) fn yield_and_close(mrb: &Mrb, io: Value, block: Proc) -> Result<Value, Error> {
    close_after(mrb, io, |io| block.call::<_, Value>(mrb, [io]))
}

/// Run `body` over `io` and close it however `body` ends, answering what
/// `body` does, as `rb_ensure` closes it; a close that fails raises in its
/// place.
pub(crate) fn close_after(
    mrb: &Mrb,
    io: Value,
    body: impl FnOnce(Value) -> Result<Value, Error>,
) -> Result<Value, Error> {
    let answer = body(io);
    io.funcall::<_, _, Value>(mrb, c"close", ())?;
    answer
}

/// The block the current method was given, if any.
pub(crate) fn current_block(mrb: &Mrb) -> Result<Option<Proc>, Error> {
    Ok(scan_args::<(), (), RArray, (), (), Option<Proc>>(mrb)?.block)
}

/// The block the current method `name` was given, raising `ArgumentError`
/// without one.
pub(crate) fn required_block(mrb: &Mrb, name: &str) -> Result<Proc, Error> {
    current_block(mrb)?.ok_or_else(|| missing_block(mrb, name))
}

/// The `ArgumentError` the method `name` raises when given no block.
pub(crate) fn missing_block(mrb: &Mrb, name: &str) -> Error {
    argument_error(mrb, &format!("{name} needs a block"))
}

/// The gem-init step named after mruby's own `mrb_init_io`; the body order
/// is the dependency order, the class before the instances built from it.
pub(crate) fn init(mrb: &Mrb) -> Result<RClass, beni::Error> {
    // Spell `Object` as the super class via the canonical
    // `mrb->object_class` field (mirrors `mrbgems/mruby-io/src/io.c`).
    // Passing a NULL super to `mrb_define_class` makes mruby emit
    // `"no super class for 'IO', Object assumed"` via `mrb_warn` on
    // every install, leaking onto the guest `stderr` capture pipe.
    let io = mrb.define_class(c"IO", mrb.class_object())?;
    define_wait_errors(mrb, io)?;
    // Registered before `File` derives from it, so a `File` carries a `Stream`.
    Stream::register_classes(mrb)?;

    // A body with a fixed argument list takes them as typed parameters;
    // the variadic ones take the call's arguments as a slice.
    io.define_singleton_method(mrb, c"new", beni::method!(io_s_new, -1))?;
    io.define_singleton_method(mrb, c"open", beni::method!(io_s_open, -1))?;
    io.define_method(mrb, c"initialize", beni::method!(io_initialize, -1))?;
    io.define_method(
        mrb,
        c"initialize_copy",
        beni::method!(io_initialize_copy, 1),
    )?;
    io.define_method(mrb, c"write", beni::method!(io_write, -1))?;
    io.define_method(mrb, c"fileno", beni::method!(io_fileno, 0))?;
    io.define_method(mrb, c"to_i", beni::method!(io_fileno, 0))?;
    io.define_method(mrb, c"print", beni::method!(io_print, -1))?;
    io.define_method(mrb, c"puts", beni::method!(io_puts, -1))?;
    io.define_method(mrb, c"printf", beni::method!(io_printf, -1))?;
    io.define_method(mrb, c"putc", beni::method!(io_putc, 1))?;
    io.define_method(mrb, c"<<", beni::method!(io_lshift, 1))?;
    io.define_method(mrb, c"tty?", beni::method!(io_tty_p, 0))?;
    io.define_method(mrb, c"isatty", beni::method!(io_tty_p, 0))?;
    io.define_method(mrb, c"sync", beni::method!(io_sync, 0))?;
    io.define_method(mrb, c"sync=", beni::method!(io_sync_set, 1))?;
    io.define_method(mrb, c"flush", beni::method!(io_flush, 0))?;

    // Construct `STDOUT` / `STDERR` and wire `$stdout` / `$stderr` to
    // them. Guests can reassign either global at script time, which is
    // the whole point of routing through the Kernel delegators that
    // `crate::kernel_ext::init` registers afterwards.
    // The standard streams are the guest's to close, as a file it opened
    // is. Built with no mode, the standard input takes the access its
    // descriptor holds, which the image is baked without asking.
    for fd in 0..=2 {
        descriptors::remember(fd);
    }
    let stdin_val = io_s_new(mrb, io, &[0i32.into_value(mrb)])?;
    let mode_str = mrb.str_new_static(b"w").as_value();
    let stdout_val = io_s_new(mrb, io, &[1i32.into_value(mrb), mode_str])?;
    let stderr_val = io_s_new(mrb, io, &[2i32.into_value(mrb), mode_str])?;
    // Only `STDERR` starts synchronous, as CRuby's; every write goes straight
    // to `write(2)` whatever the flag reads.
    Stream::update(mrb, stderr_val, |state| state.sync = true);

    mrb.define_global_const(c"STDIN", stdin_val)?;
    mrb.define_global_const(c"STDOUT", stdout_val)?;
    mrb.define_global_const(c"STDERR", stderr_val)?;

    mrb.gv_set(c"$stdin", stdin_val)?;
    mrb.gv_set(c"$stdout", stdout_val)?;
    mrb.gv_set(c"$stderr", stderr_val)?;
    Ok(io)
}

/// `IO.new(fd, mode = nil)` refuses any `fd` but the standard input, 1, 2,
/// or a file this guest opened: a preopened directory is the host's, not
/// the guest's to wrap. A captured descriptor only writes, so its `mode`
/// must be `"w"`; the standard input's and a file's mode is read as
/// `File.open` reads it, and holds the IO to it whatever more the descriptor
/// allows. Without a mode, the IO takes the access its descriptor holds, as
/// CRuby's does.
fn io_initialize(mrb: &Mrb, self_: Value, _args: &[Value]) -> Result<(), Error> {
    let args = scan_args::<(i32,), (Option<Value>,), (), (), (), ()>(mrb)?;
    let (fd,) = args.required;
    let (mode,) = args.optional;
    let Some(shared_fd) = SharedFd::of(fd) else {
        return Err(argument_error(
            mrb,
            "kobako IO only supports fd 0 (stdin), fd 1 (stdout), fd 2 (stderr), or a file this guest opened",
        ));
    };

    let Some(mode) = mode.filter(|mode| !mode.is_nil()) else {
        point_at(mrb, self_, shared_fd, None, None);
        return Ok(());
    };
    let mode = if descriptors::is_stdout_or_stderr(fd) {
        let mode = RString::from_value(mode).ok_or_else(|| errno::type_error(mrb, mode))?;
        if crate::convert::bytes_of(mrb, mode) != b"w" {
            return Err(argument_error(mrb, "kobako IO only supports mode \"w\""));
        }
        None
    } else {
        let label = format!("fd {fd}");
        let flags = crate::file::mode::open_flags(mrb, Some(mode), &label)?;
        if access_of(fd).is_none_or(|fd_flags| crate::file::mode::exceeds(flags, fd_flags)) {
            return Err(errno::error_by_name(mrb, c"EINVAL", &label));
        }
        Some(flags)
    };

    point_at(mrb, self_, shared_fd, mode, None);
    Ok(())
}

/// `dup` and `clone` copy the payload, so a copy stands for its
/// original's descriptor, which every use re-validates. What the original
/// holds from an earlier read stays its own, as CRuby's copy starts with an
/// empty buffer.
fn io_initialize_copy(mrb: &Mrb, self_: RTypedData, orig: Value) -> Result<Value, Error> {
    if let Some(mut state) = Stream::state(mrb, orig) {
        state.rbuf.clear();
        if let Err(Stream(state)) = self_.init(mrb, Stream(RefCell::new(state))) {
            let state = state.into_inner();
            Stream::update(mrb, self_.as_value(), |own| *own = state);
        }
    }
    Ok(self_.as_value())
}

/// Every byte goes out, however many writes it takes, and a failed write
/// raises the `Errno` it names, as CRuby's does, a captured output past its
/// cap included.
fn io_write(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    // The construction-time allowlist in `io_initialize` is not
    // self-enforcing: a copy keeps the descriptor after the original
    // closes it. Re-validate where the fd reaches a syscall, so the
    // restriction holds rather than being a construction-time courtesy.
    let writable_fd = || {
        let fd = open_fd_of(
            mrb,
            self_,
            "kobako IO writes only to fd 1 (stdout), fd 2 (stderr), or a file this guest opened",
        )?;
        ensure_writable(mrb, self_, fd)?;
        Ok(fd)
    };
    let mut total: i64 = 0;
    for &val in args {
        in_arena_scope(mrb, || {
            // A guest-defined `to_s` that raises propagates as an ordinary
            // guest exception instead of unwinding past this Rust frame. It may
            // close or reopen the stream, so the descriptor is read after it.
            let s = obj_as_string(mrb, val)?;
            // CRuby's `io_write` answers one empty String without asking the
            // stream; its `io_writev` asks whatever it is given.
            if args.len() == 1 && s.is_empty() {
                return Ok(());
            }
            let fd = writable_fd()?;
            // SAFETY: the slice is consumed before the next mruby call.
            let mut rest = unsafe { s.as_slice(mrb) };
            while !rest.is_empty() {
                let before = crate::stream::position(fd);
                // SAFETY: ptr / len describe a live mruby-owned
                // buffer; `write(2)` reads it without retaining.
                let n = unsafe {
                    write(
                        fd as core::ffi::c_int,
                        rest.as_ptr() as *const core::ffi::c_void,
                        rest.len(),
                    )
                };
                let Ok(n) = usize::try_from(n) else {
                    let err = std::io::Error::last_os_error();
                    crate::stream::clear_write_error(fd, before);
                    let label = crate::stream::label_of(mrb, self_);
                    return Err(errno::from_transfer(mrb, &err, &label, "writing"));
                };
                // After an append wasi-libc holds "the end", read only when
                // next asked, by when another writer may have moved it.
                let _where_it_landed = crate::stream::position(fd);
                if n == 0 {
                    break;
                }
                total = total.saturating_add(i64::try_from(n).unwrap_or(i64::MAX));
                rest = &rest[n..];
            }
            Ok(())
        })?;
    }
    if args.is_empty() {
        writable_fd()?;
    }
    Ok(total.into_value(mrb))
}

unsafe extern "C" {
    /// wasi-libc `write(2)` syscall. Declared locally because this
    /// is a libc concern, not a mruby concern — keeping it out of
    /// the wrapper's surface preserves beni's mruby-only scope. The
    /// production target (wasm32-wasip2) auto-links wasi-libc; host
    /// targets resolve the same POSIX symbol from their libc.
    fn write(fd: core::ffi::c_int, buf: *const core::ffi::c_void, n: usize) -> isize;

    /// wasi-libc `fcntl(2)`, whose `F_GETFL` names the access a
    /// descriptor holds.
    fn fcntl(fd: core::ffi::c_int, cmd: core::ffi::c_int, ...) -> core::ffi::c_int;
}

/// wasi-libc's `F_GETFL`.
const F_GETFL: core::ffi::c_int = 3;

/// The access `fd` was opened with, as `F_GETFL` answers it, `None` for a
/// descriptor that answers none. A socket goes both ways, as Linux answers,
/// where wasi-libc names neither.
fn access_of(fd: i32) -> Option<core::ffi::c_int> {
    // SAFETY: F_GETFL only reads the descriptor, and a bad one only fails.
    let flags = unsafe { fcntl(fd, F_GETFL) };
    (flags >= 0).then(|| crate::file::mode::with_socket_access(flags))
}

/// Refuse a write to `stream`, which stands for `fd`, where it was not opened
/// to write, as CRuby's `rb_io_check_writable` does ahead of a call that would
/// not reach a `write(2)` to refuse it.
pub(crate) fn ensure_writable(mrb: &Mrb, stream: Value, fd: i32) -> Result<(), Error> {
    if descriptors::is_stdout_or_stderr(fd)
        || Stream::mode(mrb, stream)
            .or_else(|| access_of(fd))
            .is_some_and(crate::file::mode::writes)
    {
        Ok(())
    } else {
        Err(errno::io_error(mrb, "not opened for writing"))
    }
}

/// Refuse a read of `stream`, which stands for `fd`, where it was not opened
/// to read, as CRuby's `rb_io_check_readable` does ahead of a call that would
/// not reach a `read(2)` to refuse it.
pub(crate) fn ensure_readable(mrb: &Mrb, stream: Value, fd: i32) -> Result<(), Error> {
    if !descriptors::is_stdout_or_stderr(fd)
        && Stream::mode(mrb, stream)
            .or_else(|| access_of(fd))
            .is_some_and(crate::file::mode::reads)
    {
        Ok(())
    } else {
        Err(errno::io_error(mrb, "not opened for reading"))
    }
}

/// A closed stream reports nothing of its descriptor, as CRuby's
/// `GetOpenFile` refuses one.
fn open_or_refuse(mrb: &Mrb, self_: Value) -> Result<(), Error> {
    if is_closed(mrb, self_) {
        Err(errno::io_error(mrb, "closed stream"))
    } else {
        Ok(())
    }
}

fn io_fileno(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    open_or_refuse(mrb, self_)?;
    Ok(fd_of(mrb, self_).into_value(mrb))
}

fn io_print(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<(), Error> {
    print_to(mrb, self_, args)
}

/// Hand each of `args`, or `$_` for none, to `out`'s `write`, as
/// `rb_io_print` does for `IO#print` and `Kernel#print` alike.
pub(crate) fn print_to(mrb: &Mrb, out: Value, args: &[Value]) -> Result<(), Error> {
    if args.is_empty() {
        return write_one(mrb, out, mrb.gv_get(c"$_")?);
    }
    for &val in args {
        in_arena_scope(mrb, || write_one(mrb, out, val))?;
    }
    Ok(())
}

fn io_puts(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<(), Error> {
    puts_to(mrb, self_, args)
}

/// Write `args` as lines to `out` through its `write`, as `rb_io_puts`.
pub(crate) fn puts_to(mrb: &Mrb, out: Value, args: &[Value]) -> Result<(), Error> {
    puts_lines(mrb, args, &mut |line| write_one(mrb, out, line))
}

/// Each piece `puts` writes for `args`, as CRuby's `rb_io_puts` takes them
/// apart: an Array's elements in turn, one met again inside itself as
/// `[...]`, a newline after each that lacks one, and a lone newline for
/// nothing at all.
pub(crate) fn puts_lines(
    mrb: &Mrb,
    args: &[Value],
    emit: &mut dyn FnMut(Value) -> Result<(), Error>,
) -> Result<(), Error> {
    if args.is_empty() {
        return emit(mrb.str_new_static(b"\n").as_value());
    }
    for &val in args {
        puts_one(mrb, val, emit)?;
    }
    Ok(())
}

/// The Arrays being taken apart are held here rather than on the guest's
/// stack, so no depth of nesting uses it up.
fn puts_one(
    mrb: &Mrb,
    val: Value,
    emit: &mut dyn FnMut(Value) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut within = Vec::new();
    let mut next = Some(val);
    loop {
        if let Some(val) = next {
            let id = val.object_id();
            match array_of(mrb, val)? {
                Some(_) if within.iter().any(|(outer, _)| *outer == id) => {
                    line_of(mrb, mrb.str_new_static(b"[...]").as_value(), emit)?;
                }
                // The C-level slots, never a Ruby `#each`, which an Array
                // subclass may override to go past the real elements.
                Some(ary) => within.push((id, LiveElements::new(mrb, ary))),
                None => in_arena_scope(mrb, || {
                    line_of(mrb, obj_as_string(mrb, val)?.as_value(), emit)
                })?,
            }
        }
        let Some((_, elements)) = within.last_mut() else {
            return Ok(());
        };
        next = elements.next();
        if next.is_none() {
            within.pop();
        }
    }
}

/// The Array `puts` takes `val` apart as, a String never being one.
fn array_of(mrb: &Mrb, val: Value) -> Result<Option<RArray>, Error> {
    match RString::from_value(val) {
        Some(_) => Ok(None),
        None => check_array_type(mrb, val),
    }
}

/// `line` unless it is empty, then a newline unless it ends in one.
fn line_of(
    mrb: &Mrb,
    line: Value,
    emit: &mut dyn FnMut(Value) -> Result<(), Error>,
) -> Result<(), Error> {
    let s = line.to_r_string(mrb)?;
    // SAFETY: the slice is dropped before the next mruby call below.
    let last = unsafe { s.as_slice(mrb) }.last().copied();
    if last.is_some() {
        emit(s.as_value())?;
    }
    if last != Some(b'\n') {
        emit(mrb.str_new_static(b"\n").as_value())?;
    }
    Ok(())
}

/// `Kernel#sprintf` is reachable through funcall despite being private,
/// since `mrb_funcall_with_block` does not consult `MRB_METHOD_PRIVATE_FL`.
fn io_printf(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<(), Error> {
    printf_to(mrb, self_, args)
}

/// Write `args` formatted to `out` through its `write`, as `rb_io_write`
/// writes what `rb_f_sprintf` made.
pub(crate) fn printf_to(mrb: &Mrb, out: Value, args: &[Value]) -> Result<(), Error> {
    let text = qnil().as_value().funcall(mrb, c"sprintf", args)?;
    write_one(mrb, out, text)
}

fn io_putc(mrb: &Mrb, self_: Value, obj: Value) -> Result<Value, Error> {
    putc_to(mrb, self_, obj)
}

/// Write one character to `out` through its `write`, answering `obj`. A
/// String's first character is its first byte in this non-UTF8 build;
/// anything else is the C `int` its number converts to, its low byte
/// written, as CRuby's `NUM2CHR` reads one.
pub(crate) fn putc_to(mrb: &Mrb, out: Value, obj: Value) -> Result<Value, Error> {
    if let Some(byte) = to_putc_byte(mrb, obj)? {
        write_one(mrb, out, mrb.str_new(&[byte])?.as_value())?;
    }
    Ok(obj)
}

fn to_putc_byte(mrb: &Mrb, obj: Value) -> Result<Option<u8>, Error> {
    if let Some(s) = RString::from_value(obj) {
        // SAFETY: the first byte is copied out before the next mruby call.
        return Ok(unsafe { s.as_slice(mrb) }.first().copied());
    }
    Ok(Some(num2int(mrb, obj)?.to_le_bytes()[0]))
}

/// The length `read` and `readpartial` are given, refusing a negative one as
/// CRuby's `io_getpartial` does.
pub(crate) fn read_length_of(mrb: &Mrb, length: Value) -> Result<usize, Error> {
    let length = to_int(mrb, length)?.to_i64(mrb)?;
    usize::try_from(length)
        .map_err(|_| argument_error(mrb, &format!("negative length {length} given")))
}

/// The length a read sizes its buffer by, as CRuby's `rb_str_new` takes one,
/// so a negative one raises what `rb_str_new` raises.
pub(crate) fn strbuf_length_of(mrb: &Mrb, length: Value) -> Result<usize, Error> {
    usize::try_from(to_int(mrb, length)?.to_i64(mrb)?)
        .map_err(|_| argument_error(mrb, "negative string size (or size too big)"))
}

/// Write each of `args` inspected to `out` through its `write`, answering
/// what `Kernel#p` answers, as `rb_p_write` does. The newline is a `write`
/// of its own, since a rebound `write` may take one argument.
pub(crate) fn p_to(mrb: &Mrb, out: Value, args: &[Value]) -> Result<Value, Error> {
    for &val in args {
        in_arena_scope(mrb, || {
            write_one(mrb, out, val.funcall(mrb, c"inspect", ())?)?;
            write_one(mrb, out, mrb.str_new_static(b"\n").as_value())
        })?;
    }
    Ok(match args {
        [] => qnil().as_value(),
        [only] => *only,
        _ => mrb.ary_new_from_values(args)?.as_value(),
    })
}

fn io_lshift(mrb: &Mrb, self_: Value, obj: Value) -> Result<Value, Error> {
    write_one(mrb, self_, obj)?;
    Ok(self_)
}

/// The sandbox pipes are never terminals.
fn io_tty_p(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    open_or_refuse(mrb, self_)?;
    Ok(false)
}

fn io_sync(mrb: &Mrb, self_: Value) -> Result<bool, Error> {
    open_or_refuse(mrb, self_)?;
    Ok(Stream::state(mrb, self_).is_some_and(|state| state.sync))
}

/// The flag keeps only whether `v` is truthy, as CRuby's does; writes go
/// straight to `write(2)` either way.
fn io_sync_set(mrb: &Mrb, self_: Value, v: Value) -> Result<Value, Error> {
    open_or_refuse(mrb, self_)?;
    Stream::update(mrb, self_, |state| state.sync = v.to_bool());
    Ok(v)
}

/// Nothing to flush, since writes go straight to `write(2)`.
fn io_flush(mrb: &Mrb, self_: Value) -> Result<Value, Error> {
    open_or_refuse(mrb, self_)?;
    Ok(self_)
}

/// Dispatches through `self.write`, so a subclass overriding `#write`
/// redirects every composite method.
pub(crate) fn write_one(mrb: &Mrb, self_: Value, val: Value) -> Result<(), Error> {
    self_.funcall::<_, _, Value>(mrb, c"write", [val])?;
    Ok(())
}

/// Which way a call that would wait was going, as CRuby's
/// `IO::WaitReadable` and `IO::WaitWritable` tell them apart.
#[derive(Clone, Copy)]
pub(crate) enum Direction {
    Read,
    Write,
}

/// `IO::WaitReadable`, `IO::WaitWritable`, and the `Errno::EAGAIN` and
/// `Errno::EINPROGRESS` each marks, as CRuby's `io.c` defines them:
/// `IO::EAGAINWaitReadable` and its kin, with the `EWOULDBLOCK` names
/// aliased, as Linux numbers both alike.
fn define_wait_errors(mrb: &Mrb, io: RClass) -> Result<(), Error> {
    let errno = mrb.module_get(c"Errno")?;
    let again: ExceptionClass = errno.const_get(mrb, c"EAGAIN")?;
    let in_progress: ExceptionClass = errno.const_get(mrb, c"EINPROGRESS")?;
    for (module, eagain_wait, ewouldblock_wait, einprogress_wait) in [
        (
            c"WaitReadable",
            c"EAGAINWaitReadable",
            c"EWOULDBLOCKWaitReadable",
            c"EINPROGRESSWaitReadable",
        ),
        (
            c"WaitWritable",
            c"EAGAINWaitWritable",
            c"EWOULDBLOCKWaitWritable",
            c"EINPROGRESSWaitWritable",
        ),
    ] {
        let marker = io.define_module(mrb, module)?;
        let class = io.define_error(mrb, eagain_wait, again)?;
        class.include_module(mrb, marker)?;
        io.const_set(mrb, ewouldblock_wait, class)?;
        io.define_error(mrb, einprogress_wait, in_progress)?
            .include_module(mrb, marker)?;
    }
    Ok(())
}

/// The `IO::EAGAINWait*` a `call` that would wait going `direction` raises,
/// as CRuby's `rb_readwrite_syserr_fail` words it.
fn would_block(mrb: &Mrb, direction: Direction, call: &str) -> Error {
    let name = match direction {
        Direction::Read => c"EAGAINWaitReadable",
        Direction::Write => c"EAGAINWaitWritable",
    };
    crate::errno::to_error(
        mrb,
        mrb.class_get(c"IO")
            .and_then(|io| io.const_get::<_, ExceptionClass>(mrb, name)),
        &format!("Resource temporarily unavailable - {call}"),
    )
}

/// What a call that would wait answers: the `IO::EAGAINWait*` it raises, or,
/// with `exception: false`, `:wait_readable` or `:wait_writable`.
pub(crate) fn would_wait(
    mrb: &Mrb,
    direction: Direction,
    call: &str,
    exception: bool,
) -> Result<Value, Error> {
    if exception {
        return Err(would_block(mrb, direction, call));
    }
    let name = match direction {
        Direction::Read => "wait_readable",
        Direction::Write => "wait_writable",
    };
    Ok(Symbol::new(mrb, name)?.as_value())
}

/// The positional arguments of `args` and the keyword Hash trailing them, as
/// mruby hands a method declared with a rest argument its keywords.
pub(crate) fn split_options(args: &[Value]) -> (&[Value], Option<RHash>) {
    match args.split_last() {
        Some((last, rest)) => match RHash::from_value(*last) {
            Some(options) => (rest, Some(options)),
            None => (args, None),
        },
        None => (args, None),
    }
}

/// The wait `sec` names, `None` for `nil`, as CRuby's `rb_time_interval`
/// reads a timeout: NaN raises `RangeError`, a negative one `ArgumentError`,
/// and one past what `time_t` counts `RangeError`.
pub(crate) fn time_interval_of(mrb: &Mrb, sec: Value) -> Result<Option<Duration>, Error> {
    if sec.is_nil() {
        return Ok(None);
    }
    // An Integer reads as itself, as `time_timespec` reads one through
    // `NUM2TIMET`: past `time_t` it raises `RangeError` before its sign is
    // asked.
    if let Some(int) = Integer::from_value(sec) {
        let seconds = int.to_i64(mrb)?;
        return match u64::try_from(seconds) {
            Ok(seconds) => Ok(Some(Duration::from_secs(seconds))),
            Err(_) => Err(argument_error(mrb, "time interval must not be negative")),
        };
    }
    let seconds = f64::try_convert(sec, mrb)?;
    let out_of_range = |shown: &str| {
        crate::errno::to_error(
            mrb,
            mrb.exception_range_error(),
            &format!("{shown} out of Time range"),
        )
    };
    if seconds.is_nan() {
        return Err(out_of_range("NaN"));
    }
    if seconds < 0.0 {
        return Err(argument_error(mrb, "time interval must not be negative"));
    }
    if seconds.is_infinite() {
        return Err(out_of_range("Inf"));
    }
    if seconds >= i64::MAX as f64 {
        return Err(out_of_range(&format!("{seconds:.6}")));
    }
    Ok(Some(Duration::from_secs_f64(seconds)))
}

/// The value may be stale: a copy keeps it after the original closes it,
/// so a caller that forwards it to a syscall must re-validate it first.
fn fd_of(mrb: &Mrb, self_: Value) -> i32 {
    Stream::state(mrb, self_)
        .and_then(|state| state.fd)
        .map_or(0, |fd| fd.as_raw_fd())
}

/// Whether `self_` stands for no descriptor: `close` released it, or no
/// `initialize` gave it one.
pub(crate) fn is_closed(mrb: &Mrb, self_: Value) -> bool {
    Stream::state(mrb, self_).is_none_or(|state| state.fd.is_none())
}

/// Takes `self_`'s descriptor from the stream, as `close` does, or `None` for
/// one that stands for none.
pub(crate) fn release(mrb: &Mrb, self_: Value) -> Option<SharedFd> {
    let mut released = None;
    Stream::update(mrb, self_, |state| released = state.fd.take());
    released
}

/// The descriptor `self_` stands for, checked again where it reaches a
/// syscall: a closed stream is an `IOError`, and one whose descriptor this
/// guest may no longer reach is `refusal`.
pub(crate) fn open_fd_of(mrb: &Mrb, self_: Value, refusal: &str) -> Result<i32, Error> {
    let Some(fd) = Stream::state(mrb, self_).and_then(|state| state.fd) else {
        return Err(errno::io_error(mrb, "closed stream"));
    };
    if !fd.is_open() {
        return Err(argument_error(mrb, refusal));
    }
    Ok(fd.as_raw_fd())
}
