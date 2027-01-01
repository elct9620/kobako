//! `TCPSocket`, one connection over wasi-libc's TCP socket, as CRuby's
//! `ext/socket/tcpsocket.c` opens one to a peer.

use std::cell::RefCell;
use std::io;
use std::net::{Ipv4Addr, Shutdown};
use std::os::fd::{AsRawFd, RawFd};
use std::task::Poll;
use std::time::Duration;

use beni::prelude::*;
use beni::scan_args::get_kwargs;
use beni::value::qnil;
use beni::{Error, ExceptionClass, Module, Mrb, RClass, RHash, TryConvert, TypedData, Value};

use super::address::{ends_of, local_of};
use super::addrinfo::{IPPROTO_TCP, SOCK_STREAM};
use super::basic::{IoState, Readiness, SocketIo, Wait};
use super::sys;
use crate::descriptors::SharedFd;
use crate::errno;
use crate::gc::{is_out_of_descriptors, retry_after_gc};
use crate::io::{Direction, current_block, split_options, time_interval_of, yield_and_close};
use crate::select::is_ready_within;

/// What a `TCPSocket` stands for, kept in its payload so a script's instance
/// variables cannot rewrite it; `None` once closed.
#[beni::wrap(class = "TCPSocket", name = "Kobako::TCPSocket")]
pub(super) struct Connection {
    open: RefCell<Option<SharedFd>>,
    io: IoState,
}

impl SocketIo for Connection {
    fn io(&self) -> &IoState {
        &self.io
    }

    /// Asking for no bytes waits until the stream is readable, then answers
    /// as the end, as a stream's `recv(2)` returning 0 reads to CRuby. Once
    /// the reading side is shut, a read takes what has arrived and answers
    /// the end rather than wait, as Linux's `tcp_recvmsg` stops at
    /// `RCV_SHUTDOWN`.
    fn receive(&self, mrb: &Mrb, max: usize, wait: Wait) -> Result<Poll<Option<Vec<u8>>>, Error> {
        if self.io().rcv_shut.get() {
            let poll = match max {
                0 => Poll::Pending,
                _ => self.receive_from_stream(mrb, max, Wait::DontWait)?,
            };
            return Ok(match poll {
                Poll::Pending => Poll::Ready(None),
                ready => ready,
            });
        }
        self.receive_from_stream(mrb, max, wait)
    }

    /// The bytes, as CRuby's `IO#write` sends all it is given and
    /// `write_nonblock` what there is room for.
    fn send(
        &self,
        mrb: &Mrb,
        bytes: &[u8],
        wait: Wait,
        call: Option<&str>,
    ) -> Result<Poll<usize>, Error> {
        let fd = self.fd(mrb)?;
        let to_error = |err| errno::from_io_in(mrb, &err, call);
        // An empty send asks too, as Linux's `tcp_sendmsg` checks the writing
        // side before the length.
        if wait == Wait::Blocking {
            let mut rest = bytes;
            loop {
                let n = sys::send(fd, rest, wait).map_err(to_error)?;
                rest = &rest[n..];
                if rest.is_empty() {
                    return Ok(Poll::Ready(bytes.len()));
                }
            }
        }
        match sys::send(fd, bytes, wait) {
            Ok(n) => Ok(Poll::Ready(n)),
            Err(err) if errno::names(&err, c"EAGAIN") => Ok(Poll::Pending),
            Err(err) => Err(to_error(err)),
        }
    }

    /// The writing side shuts through wasi-libc, sending the FIN once what
    /// was written is sent. The reading side is the guest's own to shut,
    /// since WASI's shutdown would discard what arrived; the peer is still
    /// asked for, so a socket no longer connected answers `ENOTCONN` for
    /// either side, as `inet_shutdown` does.
    fn protocol_shutdown(&self, mrb: &Mrb, how: Shutdown) -> Result<(), Error> {
        let fd = self.fd(mrb)?;
        match how {
            Shutdown::Read => sys::peer_end(fd).map(drop),
            _ => sys::shutdown_write(fd),
        }
        .map_err(|err| errno::from_io(mrb, &err, "shutdown(2)"))
    }

    fn local_end(&self, mrb: &Mrb) -> Result<(Ipv4Addr, u16), Error> {
        sys::local_end(self.fd(mrb)?).map_err(|err| errno::from_io(mrb, &err, "getsockname(2)"))
    }

    fn peer_end(&self, mrb: &Mrb) -> Result<(Ipv4Addr, u16), Error> {
        sys::peer_end(self.fd(mrb)?).map_err(|err| errno::from_io(mrb, &err, "getpeername(2)"))
    }

    fn kind(&self) -> (i32, i32) {
        (SOCK_STREAM, IPPROTO_TCP)
    }

    fn fd(&self, mrb: &Mrb) -> Result<RawFd, Error> {
        match self.open.borrow().as_ref() {
            Some(fd) => Ok(fd.as_raw_fd()),
            None => Err(errno::io_error(mrb, "closed stream")),
        }
    }

    fn protocol_readiness(&self, mrb: &Mrb, _direction: Direction) -> Result<Readiness, Error> {
        Ok(Readiness::Pending(self.fd(mrb)?))
    }

    fn close(&self) {
        if let Some(fd) = self.open.borrow_mut().take() {
            // A socket's close reports nothing of what it left unsent.
            let _ = fd.close();
        }
    }

    fn is_closed(&self) -> bool {
        self.open.borrow().is_none()
    }
}

impl Connection {
    pub(super) fn of<'a>(mrb: &Mrb, value: Value) -> Result<&'a Connection, Error> {
        <&Connection>::try_convert(value, mrb)
    }

    /// Up to `max` bytes the connection received, `None` at its end.
    fn receive_from_stream(
        &self,
        mrb: &Mrb,
        max: usize,
        wait: Wait,
    ) -> Result<Poll<Option<Vec<u8>>>, Error> {
        let fd = self.fd(mrb)?;
        if max == 0 {
            let ready = is_ready_within(fd, Direction::Read, wait.timeout())
                .map_err(|err| errno::from_io_in(mrb, &err, None))?;
            return Ok(if ready {
                Poll::Ready(None)
            } else {
                Poll::Pending
            });
        }
        match sys::receive(fd, max, wait) {
            Ok((bytes, _)) if bytes.is_empty() => Ok(Poll::Ready(None)),
            Ok((bytes, _)) => Ok(Poll::Ready(Some(bytes))),
            Err(err) if errno::names(&err, c"EAGAIN") => Ok(Poll::Pending),
            Err(err) => Err(errno::from_io_in(mrb, &err, None)),
        }
    }
}

/// Define `TCPSocket` under `ip`, its `IPSocket`, and `Socket.tcp`.
pub(super) fn init(mrb: &Mrb, socket_class: RClass, ip: RClass) -> Result<(), Error> {
    socket_class.define_singleton_method(mrb, c"tcp", beni::method!(socket_s_tcp, -1))?;
    let socket = mrb.define_class(c"TCPSocket", ip)?;
    Connection::register_classes(mrb)?;
    socket.define_singleton_method(mrb, c"new", beni::method!(tcp_socket_s_new, -1))?;
    Ok(())
}

/// `TCPSocket.new(remote_host, remote_port, local_host = nil, local_port = nil,
/// connect_timeout: nil)` connects to the IPv4 address `remote_host` names, or
/// the one its name leads to, as the network the Sandbox gives allows. A local
/// end the script chooses is bound first, as the host lets a bind take it,
/// and a connect slower than `connect_timeout` raises `IO::TimeoutError`, as
/// CRuby's does.
fn tcp_socket_s_new(mrb: &Mrb, class: RClass, args: &[Value]) -> Result<Value, Error> {
    let connection = dial(mrb, args, Caller::TcpSocketNew)?;
    Ok(mrb.wrap_as(connection, class).as_value())
}

/// `Socket.tcp(host, port, local_host = nil, local_port = nil,
/// connect_timeout: nil, resolv_timeout: nil) { |socket| }` connects as
/// `TCPSocket.new` does, answering a `TCPSocket` where CRuby's answers a
/// `Socket`, since the guest makes no raw socket. With a block it yields the
/// socket and closes it after, answering what the block answers. A connect
/// slower than `connect_timeout` raises `Errno::ETIMEDOUT`, as CRuby's does.
fn socket_s_tcp(mrb: &Mrb, _self: Value, args: &[Value]) -> Result<Value, Error> {
    let block = current_block(mrb)?;
    let connection = dial(mrb, args, Caller::SocketTcp)?;
    let socket = mrb
        .wrap_as(connection, mrb.class_get(c"TCPSocket")?)
        .as_value();
    match block {
        Some(block) => yield_and_close(mrb, socket, block),
        None => Ok(socket),
    }
}

/// Which call a connect answers for: `Socket.tcp` names its end as an
/// `Addrinfo` shows it and times out as `Errno::ETIMEDOUT`, where
/// `TCPSocket.new` quotes the host and raises `IO::TimeoutError`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Caller {
    TcpSocketNew,
    SocketTcp,
}

/// The connection `TCPSocket.new` and `Socket.tcp` open from their
/// arguments: to the IPv4 address `remote_host` names, or each its name
/// leads to in turn on a socket of its own, as CRuby's
/// `init_inetsock_internal` tries each, since wasi-libc takes no second
/// connect on a socket whose connect failed. A local end the script chooses
/// is bound first, as the host lets a bind take it. Once every address
/// failed, the last failure raises; a connect slower than `connect_timeout`
/// raises at once.
fn dial(mrb: &Mrb, args: &[Value], caller: Caller) -> Result<Connection, Error> {
    let (args, options) = split_options(args);
    mrb.check_arity(args.len(), 2..=4)?;
    let (host, port, local) = (args[0], args[1], &args[2..]);
    let Timeouts { resolv, connect } = timeouts_of(mrb, options)?;
    let resolv_timeout = || match (resolv, caller) {
        (None, _) => Ok(None),
        (Some(sec), Caller::TcpSocketNew) => time_interval_of(mrb, sec),
        (Some(sec), Caller::SocketTcp) => deadline_of(mrb, sec),
    };
    let (ips, port, message) = ends_of(mrb, host, port, &resolv_timeout, "connect(2)")?;
    let local = if local.iter().any(|end| !end.is_nil()) {
        let none = qnil().as_value();
        Some(local_of(
            mrb,
            local.first().copied().unwrap_or(none),
            local.get(1).copied().unwrap_or(none),
        )?)
    } else {
        None
    };
    let message_of = |call: &str, message: &str, (ip, port): (Ipv4Addr, u16)| match caller {
        Caller::TcpSocketNew => message.to_string(),
        Caller::SocketTcp => format!("{call} for {ip}:{port}"),
    };
    let mut last = None;
    for ip in ips {
        let attempt = || -> Result<Result<Connection, Error>, Error> {
            let call = message_of("connect(2)", &message, (ip, port));
            // CRuby's `rsock_syserr_fail_host_port` raises ETIMEDOUT as
            // `IO::TimeoutError`, while `Socket.tcp` raises it as itself.
            let to_error = |err: std::io::Error| match caller {
                Caller::TcpSocketNew if errno::names(&err, c"ETIMEDOUT") => {
                    errno::to_error(mrb, io_timeout_error(mrb), &call)
                }
                _ => errno::from_io(mrb, &err, &call),
            };
            let local_end = local.as_ref().map(|(ip, port, _)| (*ip, *port));
            let result = retry_after_gc(
                mrb,
                |err: &StartError| is_out_of_descriptors(&err.source),
                || start_connect((ip, port), local_end),
            );
            let (socket, is_connected) = match (result, &local) {
                (Ok(pair), _) => pair,
                (Err(err), Some((ip, port, message))) if err.at_bind => {
                    let bind_call = message_of("bind(2)", message, (*ip, *port));
                    return Ok(Err(errno::from_io(mrb, &err.source, &bind_call)));
                }
                (Err(err), _) => return Ok(Err(to_error(err.source))),
            };
            let fd = socket.as_raw_fd();
            if !is_connected {
                let limit = match connect {
                    Some(sec) => time_interval_of(mrb, sec)?,
                    None => None,
                };
                // A wait without end polls again until the connect ends.
                let ready = loop {
                    let ready = is_ready_within(fd, Direction::Write, limit)
                        .map_err(|err| errno::from_io(mrb, &err, "poll(2)"))?;
                    if ready || limit.is_some() {
                        break ready;
                    }
                };
                if !ready {
                    return Err(match caller {
                        Caller::TcpSocketNew => {
                            Error::new(mrb, io_timeout_error(mrb)?, "Connect timed out!")
                        }
                        Caller::SocketTcp => {
                            errno::error_by_name(mrb, c"ETIMEDOUT", "user specified timeout")
                        }
                    });
                }
                if let Err(err) = sys::connect_result(fd) {
                    return Ok(Err(to_error(err)));
                }
            }
            sys::set_waiting(fd, Wait::Blocking)
                .map_err(|err| errno::from_io(mrb, &err, "fcntl(2)"))?;
            Ok(Ok(Connection {
                open: RefCell::new(Some(socket)),
                io: IoState::new(),
            }))
        };
        match attempt()? {
            Ok(connection) => return Ok(connection),
            Err(err) => last = Some(err),
        }
    }
    Err(last.expect("a peer names at least one address"))
}

/// Why a connect could not start, and whether binding the local end is where.
struct StartError {
    source: io::Error,
    at_bind: bool,
}

/// A new socket connecting to `peer`, bound to `local` first when given, and
/// whether it connected already. The connect does not wait, so its timeout is
/// read only once it must, as CRuby's `wait_connectable` is reached only then.
fn start_connect(
    peer: (Ipv4Addr, u16),
    local: Option<(Ipv4Addr, u16)>,
) -> Result<(SharedFd, bool), StartError> {
    let to_error = |at_bind| move |source| StartError { source, at_bind };
    let socket = sys::open_tcp()
        .map(SharedFd::new)
        .map_err(to_error(false))?;
    let fd = socket.as_raw_fd();
    if let Some(local) = local {
        sys::bind(fd, local).map_err(to_error(true))?;
    }
    sys::set_waiting(fd, Wait::DontWait).map_err(to_error(false))?;
    match sys::connect(fd, peer) {
        Ok(()) => Ok((socket, true)),
        Err(err) if errno::names(&err, c"EINPROGRESS") => Ok((socket, false)),
        Err(err) => Err(to_error(false)(err)),
    }
}

/// The limits `TCPSocket.new`'s keywords set on resolving a name, read only
/// for a name, and on connecting, read only once a connect must wait, as
/// CRuby's `rsock_connect` reaches `wait_connectable` only then.
struct Timeouts {
    resolv: Option<Value>,
    connect: Option<Value>,
}

/// The limits `resolv_timeout:` and `connect_timeout:` set, refusing any
/// keyword CRuby's does not take. `fast_fallback: false` drops
/// `resolv_timeout:`, as CRuby's path without fast fallback resolves with no
/// timeout.
fn timeouts_of(mrb: &Mrb, options: Option<RHash>) -> Result<Timeouts, Error> {
    let Some(options) = options else {
        return Ok(Timeouts {
            resolv: None,
            connect: None,
        });
    };
    let kw = get_kwargs::<_, (), (Option<Value>, Option<Value>, Option<Value>), ()>(
        mrb,
        options,
        &[],
        &["resolv_timeout", "connect_timeout", "fast_fallback"],
    )?;
    let (resolv, connect, fast_fallback) = kw.optional;
    let resolv = match fast_fallback {
        Some(fast_fallback) if !fast_fallback.to_bool() => None,
        _ => resolv,
    };
    Ok(Timeouts { resolv, connect })
}

/// The wait `sec` leaves, as `Socket.tcp` reads `resolv_timeout:` into the
/// deadline `now + sec`: one already past ends at once, and NaN, which no
/// time reaches, never.
fn deadline_of(mrb: &Mrb, sec: Value) -> Result<Option<Duration>, Error> {
    let seconds = f64::try_convert(sec, mrb)?;
    Ok(match seconds {
        _ if seconds.is_nan() => None,
        _ if seconds <= 0.0 => Some(Duration::ZERO),
        _ => Some(Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX)),
    })
}

fn io_timeout_error(mrb: &Mrb) -> Result<ExceptionClass, Error> {
    mrb.class_get(c"IO")?.const_get(mrb, c"TimeoutError")
}
