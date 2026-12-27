//! The socket calls wasi-libc answers over WASI 0.2, at its own numbers. A
//! socket is a descriptor in the one table the guest's files share, as Linux
//! numbers both, and each failure is the `io::Error` its `errno` names.

use core::ffi::{c_int, c_void};
use std::io;
use std::net::Ipv4Addr;
use std::os::fd::{FromRawFd, OwnedFd, RawFd};

use super::basic::{ReceivedBytes, Wait};
use crate::gc::reserve;
use crate::wasi::MAX_READ;

/// wasi-libc's `AF_INET`.
const AF_INET: u16 = 1;
/// wasi-libc's `SOCK_STREAM` and `SOCK_DGRAM`.
const SOCK_STREAM: c_int = 6;
const SOCK_DGRAM: c_int = 5;
/// wasi-libc's `MSG_DONTWAIT`, which Linux numbers alike.
const MSG_DONTWAIT: c_int = 0x40;
/// wasi-libc's `SHUT_WR`.
const SHUT_WR: c_int = 2;
/// wasi-libc's `fcntl` commands and the flag that makes a call not wait.
const F_GETFL: c_int = 3;
const F_SETFL: c_int = 4;
const O_NONBLOCK: c_int = 4;
/// wasi-libc's `SOL_SOCKET` and `SO_ERROR`.
const SOL_SOCKET: c_int = 0x7fff_ffff;
const SO_ERROR: c_int = 4;
/// Linux's `SOL_SOCKET`; every other level and option the guest names
/// shares its number with wasi-libc.
const LINUX_SOL_SOCKET: i32 = 1;

/// wasi-libc's `struct sockaddr_in`, aligned as `__BIGGEST_ALIGNMENT__`.
#[repr(C, align(16))]
#[derive(Default)]
struct SockaddrIn {
    family: u16,
    /// In network order.
    port: [u8; 2],
    addr: [u8; 4],
}

impl SockaddrIn {
    fn of((ip, port): (Ipv4Addr, u16)) -> Self {
        Self {
            family: AF_INET,
            port: port.to_be_bytes(),
            addr: ip.octets(),
        }
    }

    /// The end it holds, `None` for a family other than IPv4's.
    fn end(&self) -> Option<(Ipv4Addr, u16)> {
        (self.family == AF_INET).then(|| (Ipv4Addr::from(self.addr), u16::from_be_bytes(self.port)))
    }
}

/// The size wasi-libc reads a `struct sockaddr_in` as.
const SOCKADDR_IN_LEN: u32 = 16;
const _: () = assert!(size_of::<SockaddrIn>() == SOCKADDR_IN_LEN as usize);

/// The size of the `int` an option holds.
const INT_LEN: u32 = 4;
const _: () = assert!(size_of::<c_int>() == INT_LEN as usize);

unsafe extern "C" {
    fn socket(domain: c_int, kind: c_int, protocol: c_int) -> c_int;
    #[link_name = "bind"]
    fn bind_raw(fd: c_int, addr: *const SockaddrIn, len: u32) -> c_int;
    #[link_name = "connect"]
    fn connect_raw(fd: c_int, addr: *const SockaddrIn, len: u32) -> c_int;
    fn recvfrom(
        fd: c_int,
        buf: *mut c_void,
        len: usize,
        flags: c_int,
        addr: *mut SockaddrIn,
        addrlen: *mut u32,
    ) -> isize;
    #[link_name = "send"]
    fn send_raw(fd: c_int, buf: *const c_void, len: usize, flags: c_int) -> isize;
    fn shutdown(fd: c_int, how: c_int) -> c_int;
    fn getsockname(fd: c_int, addr: *mut SockaddrIn, len: *mut u32) -> c_int;
    fn getpeername(fd: c_int, addr: *mut SockaddrIn, len: *mut u32) -> c_int;
    fn getsockopt(fd: c_int, level: c_int, name: c_int, val: *mut c_void, len: *mut u32) -> c_int;
    fn setsockopt(fd: c_int, level: c_int, name: c_int, val: *const c_void, len: u32) -> c_int;
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
}

/// `Ok` for a call answering 0 or more, else the failure its `errno` names.
fn checked(answer: c_int) -> io::Result<()> {
    if answer < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// A new IPv4 socket of `kind`.
fn open(kind: c_int) -> io::Result<OwnedFd> {
    // SAFETY: `socket` takes plain integers.
    let fd = unsafe { socket(c_int::from(AF_INET), kind, 0) };
    checked(fd)?;
    // SAFETY: `fd` is a descriptor `socket` just handed out, owned by no one else.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// A new IPv4 TCP socket.
pub(super) fn open_tcp() -> io::Result<OwnedFd> {
    open(SOCK_STREAM)
}

/// A new IPv4 UDP socket.
pub(super) fn open_udp() -> io::Result<OwnedFd> {
    open(SOCK_DGRAM)
}

/// Bind `fd` to `end`.
pub(super) fn bind(fd: RawFd, end: (Ipv4Addr, u16)) -> io::Result<()> {
    let addr = SockaddrIn::of(end);
    // SAFETY: `addr` lives across the call, which reads `SOCKADDR_IN_LEN` bytes.
    checked(unsafe { bind_raw(fd, &raw const addr, SOCKADDR_IN_LEN) })
}

/// Connect `fd` to `end`; one that does not wait answers `EINPROGRESS` while
/// the connect goes on.
pub(super) fn connect(fd: RawFd, end: (Ipv4Addr, u16)) -> io::Result<()> {
    let addr = SockaddrIn::of(end);
    // SAFETY: `addr` lives across the call, which reads `SOCKADDR_IN_LEN` bytes.
    checked(unsafe { connect_raw(fd, &raw const addr, SOCKADDR_IN_LEN) })
}

/// Whether a call on `fd` waits, as `O_NONBLOCK` sets it.
pub(super) fn set_waiting(fd: RawFd, wait: Wait) -> io::Result<()> {
    // SAFETY: F_GETFL only reads the descriptor's flags.
    let flags = unsafe { fcntl(fd, F_GETFL) };
    checked(flags)?;
    let flags = match wait {
        Wait::Blocking => flags & !O_NONBLOCK,
        Wait::DontWait => flags | O_NONBLOCK,
    };
    // SAFETY: F_SETFL takes the flags as an `int`.
    checked(unsafe { fcntl(fd, F_SETFL, flags) })
}

/// How a connect that went on ended, as `SO_ERROR` reads it.
pub(super) fn connect_result(fd: RawFd) -> io::Result<()> {
    match option_at(fd, SOL_SOCKET, SO_ERROR)? {
        0 => Ok(()),
        code => Err(io::Error::from_raw_os_error(code)),
    }
}

/// The flags a call under `wait` passes.
fn flags_of(wait: Wait) -> c_int {
    match wait {
        Wait::Blocking => 0,
        Wait::DontWait => MSG_DONTWAIT,
    }
}

/// Up to `max` bytes `fd` receives, as one `recvfrom` takes them, and the
/// end that sent them when the socket names one. A read asks at most
/// `MAX_READ`, as a stream answers less than it is asked and no datagram
/// exceeds it.
pub(super) fn receive(fd: RawFd, max: usize, wait: Wait) -> io::Result<ReceivedBytes> {
    let mut buf = vec![0; max.min(MAX_READ)];
    reserve(buf.len());
    let mut from = SockaddrIn::default();
    let mut len = SOCKADDR_IN_LEN;
    // SAFETY: `buf` holds `buf.len()` bytes and `from` `len`, both written
    // only within those bounds.
    let read = unsafe {
        recvfrom(
            fd,
            buf.as_mut_ptr().cast(),
            buf.len(),
            flags_of(wait),
            &raw mut from,
            &raw mut len,
        )
    };
    let read = usize::try_from(read).map_err(|_| io::Error::last_os_error())?;
    buf.truncate(read);
    let from = if len == 0 { None } else { from.end() };
    Ok((buf, from))
}

/// Send what `bytes` it takes, answering how many.
pub(super) fn send(fd: RawFd, bytes: &[u8], wait: Wait) -> io::Result<usize> {
    // SAFETY: `bytes` holds `bytes.len()` bytes the call only reads.
    let sent = unsafe { send_raw(fd, bytes.as_ptr().cast(), bytes.len(), flags_of(wait)) };
    usize::try_from(sent).map_err(|_| io::Error::last_os_error())
}

/// Shut `fd`'s writing side, sending the FIN once what was written is sent.
pub(super) fn shutdown_write(fd: RawFd) -> io::Result<()> {
    // SAFETY: `shutdown` takes plain integers.
    checked(unsafe { shutdown(fd, SHUT_WR) })
}

/// An end `answer` fills: `local` as `getsockname`, or the peer as
/// `getpeername`.
fn end_of(
    fd: RawFd,
    answer: unsafe extern "C" fn(c_int, *mut SockaddrIn, *mut u32) -> c_int,
) -> io::Result<(Ipv4Addr, u16)> {
    let mut addr = SockaddrIn::default();
    let mut len = SOCKADDR_IN_LEN;
    // SAFETY: `addr` holds `len` bytes, which the call writes within.
    checked(unsafe { answer(fd, &raw mut addr, &raw mut len) })?;
    Ok(addr.end().unwrap_or((Ipv4Addr::UNSPECIFIED, 0)))
}

/// `fd`'s own end, as `getsockname` answers it.
pub(super) fn local_end(fd: RawFd) -> io::Result<(Ipv4Addr, u16)> {
    end_of(fd, getsockname)
}

/// `fd`'s peer, as `getpeername` answers it.
pub(super) fn peer_end(fd: RawFd) -> io::Result<(Ipv4Addr, u16)> {
    end_of(fd, getpeername)
}

/// The level wasi-libc numbers Linux's `level` as.
fn level_of(level: i32) -> c_int {
    match level {
        LINUX_SOL_SOCKET => SOL_SOCKET,
        level => level,
    }
}

/// What the option at wasi-libc's `level` and `name` reads on `fd`.
fn option_at(fd: RawFd, level: c_int, name: c_int) -> io::Result<i32> {
    let mut value: c_int = 0;
    let mut len = INT_LEN;
    // SAFETY: `value` holds `len` bytes, which the call writes within.
    checked(unsafe { getsockopt(fd, level, name, (&raw mut value).cast(), &raw mut len) })?;
    Ok(value)
}

/// What the option Linux numbers `(level, name)` reads on `fd`.
pub(super) fn option(fd: RawFd, (level, name): (i32, i32)) -> io::Result<i32> {
    option_at(fd, level_of(level), name)
}

/// Set the option Linux numbers `(level, name)` on `fd` to `int`.
pub(super) fn set_option(fd: RawFd, (level, name): (i32, i32), int: i32) -> io::Result<()> {
    // SAFETY: `int` holds `INT_LEN` bytes the call only reads.
    checked(unsafe { setsockopt(fd, level_of(level), name, (&raw const int).cast(), INT_LEN) })
}
