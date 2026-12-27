//! `IO.select`, which waits on any IO the guest holds, a file's and a
//! socket's alike, as CRuby's `select(2)` takes every descriptor: each is
//! asked through wasi-libc's `poll`, so a socket's wait sleeps on the host
//! until its peer moves it.

use beni::prelude::*;
use beni::scan_args::scan_args;
use beni::value::qnil;
use beni::{Error, Integer, IntoValue, Mrb, RArray, RClass, Symbol, TryConvert, Value};
use core::ffi::{c_int, c_short};
use std::time::Duration;

use crate::io::{Direction, Stream, time_interval_of};
use crate::socket::Readiness;
use crate::{descriptors, errno, socket};

/// wasi-libc's `struct pollfd`.
#[derive(Clone, Copy)]
#[repr(C)]
struct PollFd {
    fd: c_int,
    events: c_short,
    revents: c_short,
}

/// wasi-libc's `poll.h`, which takes only these two to ask for, and reports
/// the other two whatever was asked.
const POLLRDNORM: c_short = 0x1;
const POLLWRNORM: c_short = 0x2;
const POLLERR: c_short = 0x1000;
const POLLHUP: c_short = 0x2000;

unsafe extern "C" {
    fn poll(fds: *mut PollFd, nfds: usize, timeout: c_int) -> c_int;
}

pub(crate) fn init(mrb: &Mrb, io: RClass) -> Result<(), Error> {
    io.define_singleton_method(mrb, c"select", beni::method!(io_s_select, -1))?;
    io.define_method(mrb, c"wait_readable", beni::method!(io_wait_readable, -1))?;
    io.define_method(mrb, c"wait_writable", beni::method!(io_wait_writable, -1))?;
    io.define_method(mrb, c"wait", beni::method!(io_wait, -1))?;
    io.const_set(mrb, c"READABLE", IO_READABLE)?;
    io.const_set(mrb, c"PRIORITY", IO_PRIORITY)?;
    io.const_set(mrb, c"WRITABLE", IO_WRITABLE)?;
    Ok(())
}

/// Ask `fds` through wasi-libc's `poll` at most `timeout` milliseconds, `-1`
/// without end.
fn poll_fds(fds: &mut [PollFd], timeout: c_int) -> std::io::Result<()> {
    // SAFETY: `fds` holds `fds.len()` initialised entries poll writes back.
    if unsafe { poll(fds.as_mut_ptr(), fds.len(), timeout) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Whether `fd` came back ready for what it asked.
fn is_ready(fd: &PollFd) -> bool {
    fd.revents & (fd.events | POLLERR | POLLHUP) != 0
}

/// The events a wait for `direction` asks `poll` for.
fn events_of(direction: Direction) -> c_short {
    match direction {
        Direction::Read => POLLRDNORM,
        Direction::Write => POLLWRNORM,
    }
}

/// Whether `fd` comes ready for `direction` within `limit`; no limit waits
/// until it does.
pub(crate) fn is_ready_within(
    fd: c_int,
    direction: Direction,
    limit: Option<Duration>,
) -> std::io::Result<bool> {
    let mut request = [PollFd {
        fd,
        events: events_of(direction),
        revents: 0,
    }];
    poll_fds(&mut request, millis_of(limit))?;
    Ok(is_ready(&request[0]))
}

/// `limit` as poll's milliseconds, rounded up so a short one still waits;
/// no limit is `-1`, which waits without end.
fn millis_of(limit: Option<Duration>) -> c_int {
    match limit {
        Some(wait) => c_int::try_from(wait.as_nanos().div_ceil(1_000_000)).unwrap_or(c_int::MAX),
        None => -1,
    }
}

/// Wait at most `timeout` milliseconds, `-1` without end, until any of
/// `targets` is ready, answering which are. A socket that can never become
/// ready waits as the longest clock `poll` takes: a live clock lasts until
/// the deadline, as Linux's blocks, and a hermetic one is due at once, as
/// any clock without a host-side producer beside it is.
fn wait_any(
    mrb: &Mrb,
    targets: &[(Readiness, c_short)],
    timeout: c_int,
) -> Result<Vec<bool>, Error> {
    let mut ready = vec![false; targets.len()];
    let mut fds = Vec::new();
    let mut inert = false;
    for (i, (target, events)) in targets.iter().enumerate() {
        match target {
            Readiness::Ready => ready[i] = true,
            Readiness::Pending(fd) => fds.push((
                i,
                PollFd {
                    fd: *fd,
                    events: *events,
                    revents: 0,
                },
            )),
            Readiness::Inert => inert = true,
        }
    }
    let timeout = match timeout {
        _ if ready.contains(&true) => 0,
        -1 if inert && fds.is_empty() => c_int::MAX,
        timeout => timeout,
    };
    if fds.is_empty() && ready.contains(&true) {
        return Ok(ready);
    }
    let mut requests: Vec<PollFd> = fds.iter().map(|(_, fd)| *fd).collect();
    poll_fds(&mut requests, timeout).map_err(|err| errno::from_io(mrb, &err, "select(2)"))?;
    for ((i, _), fd) in fds.iter().zip(&requests) {
        ready[*i] |= is_ready(fd);
    }
    Ok(ready)
}

/// `wait_readable(timeout = nil)` answers the IO once a read would not wait,
/// `true` when its buffer already holds bytes, or `nil` at the timeout, as
/// CRuby's `rb_io_wait` polls the one descriptor `IO.select` would.
fn io_wait_readable(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    wait_for(mrb, self_, args, IO_READABLE)
}

/// `wait_writable(timeout = nil)` answers the IO once a write would not wait,
/// or `nil` at the timeout.
fn io_wait_writable(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    wait_for(mrb, self_, args, IO_WRITABLE)
}

/// `IO::READABLE`, `IO::PRIORITY`, and `IO::WRITABLE`, the event bits
/// `IO#wait` takes; no wait of the guest's ever finds priority data.
const IO_READABLE: i64 = 1;
const IO_PRIORITY: i64 = 2;
const IO_WRITABLE: i64 = 4;

/// `wait(events, timeout)` answers the events that came ready, and
/// `wait(timeout = nil, *modes)` the IO, `:read` when no mode is named, as
/// CRuby's `io_wait` reads them: two arguments, neither a Symbol, are the
/// events and the timeout; otherwise each Symbol is a mode and the one other
/// argument the timeout, which `rb_time_interval` reads, so `nil` raises
/// `TypeError`. Bytes already buffered answer at once, `true` in the second
/// form. A timeout answers `nil`.
fn io_wait(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let fast = args.len() == 2 && args.iter().all(|arg| Symbol::from_value(*arg).is_none());
    let (events, timeout) = if fast {
        let events = i64::from(crate::convert::num2int(mrb, args[0])?);
        if events <= 0 {
            return Err(crate::errno::argument_error(
                mrb,
                "Events must be positive integer!",
            ));
        }
        (events, Some(args[1]).filter(|timeout| !timeout.is_nil()))
    } else {
        events_and_timeout_of(mrb, args)?
    };
    if events & IO_READABLE != 0 && read_pending(mrb, self_) {
        return Ok(if fast {
            IO_READABLE.into_value(mrb)
        } else {
            true.into_value(mrb)
        });
    }
    let targets = targets_of(mrb, self_, events)?;
    let mask = wait_for_ready(mrb, targets, timeout)?;
    Ok(match (mask, fast) {
        (0, _) => qnil().as_value(),
        (mask, true) => mask.into_value(mrb),
        (_, false) => self_,
    })
}

/// The events each Symbol of `args` names and the one other argument, the
/// timeout, as `io_wait` reads them past its two-argument form, each in
/// turn: no mode is `IO::READABLE`, an unknown one raises `ArgumentError`,
/// a timeout `rb_time_interval` refuses raises as it is met, and a second
/// timeout raises `ArgumentError`.
fn events_and_timeout_of(mrb: &Mrb, args: &[Value]) -> Result<(i64, Option<Value>), Error> {
    let mut events = 0;
    let mut timeout = None;
    for arg in args {
        if let Some(mode) = Symbol::from_value(*arg) {
            let name = mode.name(mrb)?;
            events |= match name.as_str() {
                "r" | "read" | "readable" => IO_READABLE,
                "w" | "write" | "writable" => IO_WRITABLE,
                "rw" | "read_write" | "readable_writable" => IO_READABLE | IO_WRITABLE,
                _ => {
                    let message = format!("unsupported mode: {name}");
                    return Err(crate::errno::argument_error(mrb, &message));
                }
            };
        } else if timeout.is_none() {
            if arg.is_nil() {
                return Err(errno::to_error(
                    mrb,
                    mrb.exception_type_error(),
                    "can't convert NilClass into time interval",
                ));
            }
            time_interval_of(mrb, *arg)?;
            timeout = Some(*arg);
        } else {
            return Err(crate::errno::argument_error(
                mrb,
                "timeout given more than once",
            ));
        }
    }
    Ok((if events == 0 { IO_READABLE } else { events }, timeout))
}

/// What `wait_readable` and `wait_writable` answer for `event`: the IO once
/// it comes ready, `true` when a read finds bytes buffered, or `nil` at the
/// timeout, the IO's way checked before its buffer, as CRuby's
/// `rb_io_check_readable` comes before `rb_io_read_pending`.
fn wait_for(mrb: &Mrb, self_: Value, args: &[Value], event: i64) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 0..=1)?;
    let timeout = args.first().copied();
    let targets = targets_of(mrb, self_, event)?;
    if event == IO_READABLE && read_pending(mrb, self_) {
        return Ok(true.into_value(mrb));
    }
    Ok(match wait_for_ready(mrb, targets, timeout)? {
        0 => qnil().as_value(),
        _ => self_,
    })
}

/// Whether `io`, a stream or a socket, holds bytes its next read answers
/// without waiting, as CRuby's `rb_io_read_pending` asks before `select(2)`.
fn read_pending(mrb: &Mrb, io: Value) -> bool {
    Stream::holds_buffered(mrb, io) || socket::holds_buffered(mrb, io)
}

/// What a wait on `io` watches for each of `events`, `IO::READABLE` and
/// `IO::WRITABLE`, beside the bit it answers for.
fn targets_of(mrb: &Mrb, io: Value, events: i64) -> Result<Vec<(i64, Readiness, c_short)>, Error> {
    [(IO_READABLE, POLLRDNORM), (IO_WRITABLE, POLLWRNORM)]
        .into_iter()
        .filter(|(bit, _)| events & bit != 0)
        .map(|(bit, poll)| Ok((bit, wait_target_of(mrb, io, poll)?, poll)))
        .collect()
}

/// Wait until `targets` come ready or `timeout` passes, answering the bits
/// of those that came ready, 0 at the timeout.
fn wait_for_ready(
    mrb: &Mrb,
    targets: Vec<(i64, Readiness, c_short)>,
    timeout: Option<Value>,
) -> Result<i64, Error> {
    let (bits, targets): (Vec<i64>, Vec<(Readiness, c_short)>) = targets
        .into_iter()
        .map(|(bit, target, poll)| (bit, (target, poll)))
        .unzip();
    let ready = wait_any(mrb, &targets, to_millis(mrb, timeout)?)?;
    Ok(bits
        .iter()
        .zip(&ready)
        .filter(|(_, ready)| **ready)
        .fold(0, |mask, (bit, _)| mask | bit))
}

/// The way a wait for `events` watches a socket, as `events_of` asks it.
fn direction_of(events: c_short) -> Direction {
    match events {
        POLLRDNORM => Direction::Read,
        _ => Direction::Write,
    }
}

/// What a wait on `io` watches, refusing a stream not opened for the way it
/// waits, as CRuby's `IOError` does: a captured stream only writes.
fn wait_target_of(mrb: &Mrb, io: Value, events: c_short) -> Result<Readiness, Error> {
    if let Some(readiness) = socket::readiness_of(mrb, io, direction_of(events))? {
        return Ok(readiness);
    }
    let fd = crate::io::open_fd_of(mrb, io, crate::stream::REACH_REFUSAL)?;
    let (opened, refusal) = match events {
        POLLRDNORM => (
            !descriptors::is_stdout_or_stderr(fd) && crate::io::is_opened_to_read(fd),
            "not opened for reading",
        ),
        _ => (
            descriptors::is_stdout_or_stderr(fd) || crate::io::is_opened_to_write(fd),
            "not opened for writing",
        ),
    };
    if opened {
        Ok(Readiness::Pending(fd))
    } else {
        Err(errno::io_error(mrb, refusal))
    }
}

/// One object a select names, the IO it stands for, and which of its sets it
/// stands in.
struct WatchedIo {
    object: Value,
    io: Value,
    events: c_short,
}

/// The IO `object` stands for, as CRuby's `rb_io_get_io` converts it: itself
/// when an IO, else what its `to_io` answers; anything else raises
/// `TypeError`.
fn to_io(mrb: &Mrb, object: Value) -> Result<Value, Error> {
    let io_class = mrb.class_get(c"IO")?.as_value();
    let is_io = |value: Value| value.funcall::<_, _, bool>(mrb, c"is_a?", [io_class]);
    if is_io(object)? {
        return Ok(object);
    }
    let Some(io) = crate::convert::check_funcall(mrb, object, c"to_io")? else {
        let message = format!(
            "no implicit conversion of {} into IO",
            crate::errno::type_name_of(mrb, object)
        );
        return Err(Error::new(mrb, mrb.exception_type_error()?, &message));
    };
    if !is_io(io)? {
        let class = object.classname(mrb);
        let message = format!(
            "can't convert {class} to IO ({class}#to_io gives {})",
            crate::errno::type_name_of(mrb, io)
        );
        return Err(Error::new(mrb, mrb.exception_type_error()?, &message));
    }
    Ok(io)
}

/// `IO.select(read, write = nil, error = nil, timeout = nil)` answers
/// `[readable, writable, []]` once one is ready, or `nil` at the timeout. The
/// third set is converted as CRuby's is but waits for nothing, since WASI
/// reports no exceptional condition. A select of nothing with no timeout
/// raises `Errno::ENOTSUP`, where CRuby's waits forever.
fn io_s_select(mrb: &Mrb, _self: Value, _args: &[Value]) -> Result<Value, Error> {
    let args =
        scan_args::<(Value,), (Option<Value>, Option<Value>, Option<Value>), (), (), (), ()>(mrb)?;
    let (read,) = args.required;
    let (write, error, timeout) = args.optional;
    // The timeout is read first, and then the read, write, and error sets in
    // turn, as CRuby's `rb_f_select` reads it before `select_internal`.
    let millis = to_millis(mrb, timeout)?;
    let mut watched_ios = Vec::new();
    for (set, events) in [(Some(read), POLLRDNORM), (write, POLLWRNORM)] {
        let Some(set) = set.filter(|set| !set.is_nil()) else {
            continue;
        };
        let set = RArray::try_convert(set, mrb)?;
        for object in set.iter(mrb) {
            watched_ios.push(WatchedIo {
                object,
                io: to_io(mrb, object)?,
                events,
            });
        }
    }
    if let Some(error) = error.filter(|set| !set.is_nil()) {
        let error = RArray::try_convert(error, mrb)?;
        for object in error.iter(mrb) {
            to_io(mrb, object)?;
        }
    }
    let buffered = watched_ios
        .iter()
        .any(|w| w.events == POLLRDNORM && read_pending(mrb, w.io));
    let timeout = if buffered { 0 } else { millis };
    // Every call into the script, a `fileno` it defined among them, runs
    // before any socket is read for its descriptor, so a socket one closed
    // raises `IOError` rather than poll a descriptor it gave back.
    let fds = watched_ios
        .iter()
        .map(|w| {
            if socket::is_open_socket(mrb, w.io)? {
                return Ok(None);
            }
            let fd = w.io.funcall::<_, _, Value>(mrb, c"fileno", ())?;
            let fd = Integer::try_convert(fd, mrb)?;
            crate::convert::num2int(mrb, fd.as_value()).map(Some)
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let targets = watched_ios
        .iter()
        .zip(fds)
        .map(|(w, fd)| {
            let target = match fd {
                Some(fd) => Readiness::Pending(fd),
                None => socket::select_readiness_of(mrb, w.io, direction_of(w.events))?,
            };
            Ok((target, w.events))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let ready = wait_any(mrb, &targets, timeout)?;
    let (readable, writable) = (mrb.ary_new(), mrb.ary_new());
    let mut any = false;
    for (w, is_ready) in watched_ios.iter().zip(ready) {
        let pending = w.events == POLLRDNORM && read_pending(mrb, w.io);
        if pending || is_ready {
            any = true;
            match w.events {
                POLLRDNORM => readable.push(mrb, w.object)?,
                _ => writable.push(mrb, w.object)?,
            }
        }
    }
    if !any {
        return Ok(qnil().as_value());
    }
    let answer = mrb.ary_new();
    answer.push(mrb, readable.as_value())?;
    answer.push(mrb, writable.as_value())?;
    answer.push(mrb, mrb.ary_new().as_value())?;
    Ok(answer.as_value())
}

/// A timeout in seconds as poll's milliseconds, as `millis_of` reads it;
/// `nil` waits without end.
fn to_millis(mrb: &Mrb, timeout: Option<Value>) -> Result<c_int, Error> {
    let Some(timeout) = timeout else {
        return Ok(-1);
    };
    Ok(millis_of(time_interval_of(mrb, timeout)?))
}
