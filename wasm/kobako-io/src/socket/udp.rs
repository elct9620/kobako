//! `UDPSocket` over wasi-libc's UDP socket. The guest only sends to a peer
//! it names: a socket binds to any address on an ephemeral port, then streams
//! with the one peer a `connect` names, as Linux's connected UDP socket does.

use std::cell::RefCell;
use std::ffi::CStr;
use std::net::{IpAddr, Ipv4Addr, Shutdown};
use std::os::fd::{AsRawFd, RawFd};
use std::task::Poll;

use beni::prelude::*;
use beni::{Error, IntoValue, Mrb, RClass, TryConvert, TypedData, Value};

use super::address::{end_of, ends_of, local_of, no_timeout};
use super::addrinfo::{IPPROTO_UDP, SOCK_DGRAM};
use super::basic::{
    IoState, Readiness, ReceivedBytes, RecvType, SocketIo, Wait, exception_option_of, ready_of,
    receive_past_buffer, send_args_of,
};
use super::ip::local_end_of;
use super::{AF_INET, family_of, sys};
use crate::descriptors::SharedFd;
use crate::errno;
use crate::gc::{is_out_of_descriptors, retry_after_gc};
use crate::io::Direction;

/// A datagram received, and the end that sent it.
type Datagram = (Vec<u8>, (Ipv4Addr, u16));

struct OpenSocket {
    fd: SharedFd,
    /// The peer the last `connect` reached, as the guest named it.
    peer: Option<(Ipv4Addr, u16)>,
    /// `shutdown` shut the sending side, so a send answers `EPIPE`. WASI 0.2
    /// names no shutdown for UDP, so the guest keeps it itself.
    send_shut: bool,
}

impl OpenSocket {
    /// Refuse a send with the `Errno` name Linux answers: an address other
    /// than the peer first, as the socket hooks judge before the protocol;
    /// then no peer, then a shut sending side, in `udp_sendmsg`'s order.
    /// `names_peer` says whether the address a send names is the peer,
    /// `None` when it names none.
    fn ensure_sends(&self, names_peer: Option<bool>) -> Result<RawFd, &'static CStr> {
        match (self.peer, names_peer) {
            (_, Some(false)) => Err(c"EACCES"),
            (None, _) => Err(c"EDESTADDRREQ"),
            _ if self.send_shut => Err(c"EPIPE"),
            (Some(_), _) => Ok(self.fd.as_raw_fd()),
        }
    }
}

/// What a `UDPSocket` stands for, kept in its payload so a script's instance
/// variables cannot rewrite it; `None` once closed.
#[beni::wrap(class = "UDPSocket", name = "Kobako::UDPSocket")]
struct Datagrams {
    open: RefCell<Option<OpenSocket>>,
    io: IoState,
}

impl SocketIo for Datagrams {
    fn io(&self) -> &IoState {
        &self.io
    }

    /// The next datagram, cut to `max`, as a datagram socket's read fills
    /// CRuby's buffer with one. An empty datagram is the end for that read
    /// alone, as `read(2)` answering 0 is to CRuby's IO, and the next read
    /// takes the next datagram.
    fn receive(&self, mrb: &Mrb, max: usize, wait: Wait) -> Result<Poll<Option<Vec<u8>>>, Error> {
        let poll = self.with(mrb, |open| receive_from(mrb, open, max, "read(2)", wait))?;
        Ok(poll.map(|(data, _)| Some(data).filter(|data| !data.is_empty())))
    }

    /// The next datagram, cut to `max`, and the peer that sent it.
    fn receive_from(
        &self,
        mrb: &Mrb,
        max: usize,
        wait: Wait,
        call: &str,
    ) -> Result<Poll<Option<ReceivedBytes>>, Error> {
        let poll = self.with(mrb, |open| receive_from(mrb, open, max, call, wait))?;
        Ok(poll.map(|(data, from)| Some((data, Some(from)))))
    }

    /// `bytes` as one datagram to the peer, as `write(2)` on a connected
    /// datagram socket sends; with no peer it raises `Errno::EDESTADDRREQ`,
    /// carrying no call, as CRuby's `IO#write` does. `UDPSocket#send` answers
    /// on its own, so nothing names a call here.
    fn send(
        &self,
        mrb: &Mrb,
        bytes: &[u8],
        wait: Wait,
        _call: Option<&str>,
    ) -> Result<Poll<usize>, Error> {
        let poll = self.with(mrb, |open| match open.ensure_sends(None) {
            Ok(fd) => send_datagram(mrb, fd, bytes, "write(2)", wait),
            Err(name) => Err(errno::error_alone(mrb, name)),
        })?;
        Ok(poll.map(|()| bytes.len()))
    }

    /// Mark the sending side shut too, as Linux's `inet_shutdown` does, and
    /// then raise `Errno::ENOTCONN` for one with no peer, which keeps the
    /// marks. Shutting the sending side refuses later sends; what arrives
    /// still reads.
    fn protocol_shutdown(&self, mrb: &Mrb, how: Shutdown) -> Result<(), Error> {
        self.with(mrb, |open| {
            open.send_shut |= how != Shutdown::Read;
            match open.peer {
                Some(_) => Ok(()),
                None => Err(errno::error_by_name(mrb, c"ENOTCONN", "shutdown(2)")),
            }
        })
    }

    /// The socket's own end; one not bound yet answers the unspecified
    /// address.
    fn local_end(&self, mrb: &Mrb) -> Result<(Ipv4Addr, u16), Error> {
        local_end_of(mrb, sys::local_end(self.fd(mrb)?))
    }

    fn peer_end(&self, mrb: &Mrb) -> Result<(Ipv4Addr, u16), Error> {
        self.with(mrb, |open| match open.peer {
            Some(peer) => Ok(peer),
            None => Err(errno::error_by_name(mrb, c"ENOTCONN", "getpeername(2)")),
        })
    }

    fn kind(&self) -> (i32, i32) {
        (SOCK_DGRAM, IPPROTO_UDP)
    }

    fn fd(&self, mrb: &Mrb) -> Result<RawFd, Error> {
        self.with(mrb, |open| Ok(open.fd.as_raw_fd()))
    }

    /// A socket with no peer never reads and answers a write at once, as a
    /// write raises `Errno::EDESTADDRREQ` without waiting.
    fn protocol_readiness(&self, mrb: &Mrb, direction: Direction) -> Result<Readiness, Error> {
        self.with(mrb, |open| {
            Ok(match (direction, open.peer) {
                (Direction::Read, Some(_)) => Readiness::Pending(open.fd.as_raw_fd()),
                (Direction::Read, None) => Readiness::Inert,
                (Direction::Write, Some(_)) if !open.send_shut => {
                    Readiness::Pending(open.fd.as_raw_fd())
                }
                (Direction::Write, _) => Readiness::Ready,
            })
        })
    }

    fn close(&self) {
        if let Some(open) = self.open.borrow_mut().take() {
            // A socket's close reports nothing of what it left unsent.
            let _ = open.fd.close();
        }
    }

    fn is_closed(&self) -> bool {
        self.open.borrow().is_none()
    }
}

/// The `UDPSocket` `value` stands for, as a socket a read takes bytes from.
pub(super) fn source_of<'a>(mrb: &Mrb, value: Value) -> Result<&'a dyn SocketIo, Error> {
    Ok(Datagrams::of(mrb, value)?)
}

impl Datagrams {
    fn of<'a>(mrb: &Mrb, value: Value) -> Result<&'a Datagrams, Error> {
        <&Datagrams>::try_convert(value, mrb)
    }

    fn with<T>(
        &self,
        mrb: &Mrb,
        call: impl FnOnce(&mut OpenSocket) -> Result<T, Error>,
    ) -> Result<T, Error> {
        match self.open.borrow_mut().as_mut() {
            Some(open) => call(open),
            None => Err(errno::io_error(mrb, "closed stream")),
        }
    }
}

pub(super) fn init(mrb: &Mrb, ip_socket: RClass) -> Result<(), Error> {
    // A socket is an IO, as CRuby's `UDPSocket < IPSocket < BasicSocket < IO`.
    let socket = mrb.define_class(c"UDPSocket", ip_socket)?;
    Datagrams::register_classes(mrb)?;
    socket.define_singleton_method(mrb, c"new", beni::method!(udp_socket_s_new, -1))?;
    socket.define_method(mrb, c"bind", beni::method!(udp_socket_bind, 2))?;
    socket.define_method(mrb, c"connect", beni::method!(udp_socket_connect, 2))?;
    socket.define_method(mrb, c"send", beni::method!(udp_socket_send, -1))?;
    socket.define_method(
        mrb,
        c"recvfrom_nonblock",
        beni::method!(udp_socket_recvfrom_nonblock, -1),
    )?;
    Ok(())
}

/// Whether `family` names IPv4; a name no family has raises `SocketError`.
fn is_inet(mrb: &Mrb, family: Value) -> Result<bool, Error> {
    Ok(family_of(mrb, family)?.ip_number() == Some(AF_INET))
}

/// `UDPSocket.new(family = AF_INET)` makes an unbound IPv4 socket; any other
/// family raises `Errno::EAFNOSUPPORT`, as `socket(2)` answers IPv6 here and
/// an unknown family everywhere.
fn udp_socket_s_new(mrb: &Mrb, class: RClass, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 0..=1)?;
    if let Some(family) = args.first()
        && !is_inet(mrb, *family)?
    {
        return Err(errno::error_by_name(
            mrb,
            c"EAFNOSUPPORT",
            "socket(2) - udp",
        ));
    }
    let fd = retry_after_gc(mrb, is_out_of_descriptors, sys::open_udp)
        .map(SharedFd::new)
        .map_err(|err| errno::from_io(mrb, &err, "socket(2) - udp"))?;
    let datagrams = Datagrams {
        open: RefCell::new(Some(OpenSocket {
            fd,
            peer: None,
            send_shut: false,
        })),
        io: IoState::new(),
    };
    Ok(mrb.wrap_as(datagrams, class).as_value())
}

/// Raise `IOError` for a closed socket before a call looks its host up, as
/// CRuby's `bind`, `connect`, and `send` check the open file before
/// `rsock_addrinfo`.
fn ensure_open(mrb: &Mrb, self_: Value) -> Result<(), Error> {
    Datagrams::of(mrb, self_)?.with(mrb, |_| Ok(()))
}

/// `bind(host, port)` binds to the local end they name, as the host lets a
/// bind take it; a second bind raises `Errno::EINVAL`, as Linux's.
fn udp_socket_bind(mrb: &Mrb, self_: Value, host: Value, port: Value) -> Result<Value, Error> {
    ensure_open(mrb, self_)?;
    let (ip, port, call) = local_of(mrb, host, port)?;
    Datagrams::of(mrb, self_)?.with(mrb, |open| {
        sys::bind(open.fd.as_raw_fd(), (ip, port)).map_err(|err| errno::from_io(mrb, &err, &call))
    })?;
    Ok(0.into_value(mrb))
}

/// `connect(host, port)` streams with the peer `host` and `port` name, or the
/// first address its name leads to the host lets it stream with, as CRuby's
/// `udp_connect` tries each; the last refusal raises. It binds first if no
/// bind came before, as Linux's autobind does; a socket bound already, by
/// `bind` or an earlier `connect`, keeps its end.
fn udp_socket_connect(mrb: &Mrb, self_: Value, host: Value, port: Value) -> Result<Value, Error> {
    ensure_open(mrb, self_)?;
    let (ips, port, call) = ends_of(mrb, host, port, &no_timeout, "connect(2)")?;
    Datagrams::of(mrb, self_)?.with(mrb, |open| {
        open.peer = None;
        let mut last = None;
        for ip in ips {
            let fd = open.fd.as_raw_fd();
            match retry_after_gc(mrb, is_out_of_descriptors, || sys::connect(fd, (ip, port))) {
                Ok(()) => {
                    open.peer = Some((ip, port));
                    return Ok(());
                }
                Err(err) => last = Some(err),
            }
        }
        let last = last.expect("a peer names at least one address");
        Err(errno::from_io(mrb, &last, &call))
    })?;
    Ok(0.into_value(mrb))
}

/// `send(mesg, flags[, dest | host, port])` sends one datagram to the peer,
/// waiting for room; `dest`, a `sockaddr` String or an `Addrinfo`, names an
/// address as CRuby's `sendto` takes one, and `host` is looked up, its name
/// keeping the address `connect` was given, so the peer is judged by
/// address, as WASI 0.2's UDP compares one. One to another address raises
/// `Errno::EACCES`, and one with no peer at all `Errno::EDESTADDRREQ`, as
/// Linux's.
fn udp_socket_send(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    mrb.check_arity(args.len(), 2..=4)?;
    let (mesg, flags) = (args[0], args[1]);
    let (dest, host_port) = match args[2..] {
        [host, port] => (None, Some((host, port))),
        [dest] => (Some(dest), None),
        _ => (None, None),
    };
    let send = send_args_of(mrb, self_, mesg, flags, dest, host_port.is_some())?;
    let (data, call) = (send.bytes, send.call);
    // The address a send names, and the words its `Errno` carries.
    let target = match (send.dest, host_port) {
        (Some(sockaddr), _) => match end_of(mrb, sockaddr)? {
            (IpAddr::V4(ip), port) => Some((vec![ip], port, call.to_string())),
            (IpAddr::V6(_), _) => return Err(errno::error_by_name(mrb, c"EAFNOSUPPORT", call)),
        },
        (None, Some((host, port))) => Some(ends_of(mrb, host, port, &no_timeout, call)?),
        (None, None) => None,
    };
    // Whether an address the send names is the peer, `None` when it names
    // none; a name's addresses are tried in turn, as CRuby's `udp_send` tries
    // each, so one of them naming the peer sends.
    let (names_peer, call) = match target {
        Some((ips, number, call)) => {
            let names_peer = Datagrams::of(mrb, self_)?.with(mrb, |open| {
                Ok(open
                    .peer
                    .is_some_and(|peer| ips.iter().any(|ip| peer == (*ip, number))))
            })?;
            (Some(names_peer), call)
        }
        None => (None, call.to_string()),
    };
    Datagrams::of(mrb, self_)?.with(mrb, |open| match open.ensure_sends(names_peer) {
        Ok(fd) => send_datagram(mrb, fd, &data, &call, Wait::Blocking).map(ready_of),
        Err(name) => Err(errno::error_by_name(mrb, name, &call)),
    })?;
    Ok(data.len().into_value(mrb))
}

/// Send `data` to the peer as one datagram, waiting for room unless `wait`
/// does not wait.
fn send_datagram(
    mrb: &Mrb,
    fd: RawFd,
    data: &[u8],
    call: &str,
    wait: Wait,
) -> Result<Poll<()>, Error> {
    match sys::send(fd, data, wait) {
        Ok(_) => Ok(Poll::Ready(())),
        Err(err) if errno::names(&err, c"EAGAIN") => Ok(Poll::Pending),
        Err(err) => Err(errno::from_io(mrb, &err, call)),
    }
}

/// The next datagram `open` reads from its peer, cut to `maxlen`, and who
/// sent it, waiting for one unless `wait` does not wait; with no peer
/// nothing can arrive, so `call` raises `Errno::EACCES`.
fn receive_from(
    mrb: &Mrb,
    open: &mut OpenSocket,
    maxlen: usize,
    call: &str,
    wait: Wait,
) -> Result<Poll<Datagram>, Error> {
    let Some(peer) = open.peer else {
        return Err(errno::error_by_name(mrb, c"EACCES", call));
    };
    match sys::receive(open.fd.as_raw_fd(), maxlen, wait) {
        Ok((data, from)) => Ok(Poll::Ready((data, from.unwrap_or(peer)))),
        Err(err) if errno::names(&err, c"EAGAIN") => Ok(Poll::Pending),
        Err(err) => Err(errno::from_io(mrb, &err, call)),
    }
}

/// `recvfrom_nonblock(maxlen, flags = 0, outbuf = nil, exception: true)`
/// answers as `recvfrom` does, at once: with no datagram come yet it raises
/// `IO::EAGAINWaitReadable`, or answers `:wait_readable` with
/// `exception: false`.
fn udp_socket_recvfrom_nonblock(mrb: &Mrb, self_: Value, args: &[Value]) -> Result<Value, Error> {
    let (args, exception) = exception_option_of(mrb, args)?;
    let recv_type = RecvType::new(Wait::DontWait, true).with_exception(exception);
    receive_past_buffer(mrb, self_, args, recv_type)
}
