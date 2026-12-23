//! The `wasi:sockets` resources a guest holds, and the translations between
//! `wasi:sockets` and the runtime: an address, and the error code each POSIX
//! name maps to, as the WIT's "typical errors" lists pair them; and what the
//! Wasm Driver answers each call on them. Without an egress Grant the guest
//! makes no socket, as wasmtime-wasi's host with sockets disallowed answers;
//! with one, each connect passes the Invocation's ruleset and dials through
//! its network stack.

use std::any::Any;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, SocketAddrV4, SocketAddrV6};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kobako_runtime::Errno;
use kobako_runtime::net::{
    AddressFamily, LookupError, MAX_DATAGRAM, MAX_TCP_KEEPCNT, MAX_TCP_KEEPIDLE, MAX_TCP_KEEPINTVL,
    NameLookup, Namespace, ProtoOps, SockOpt, TcpSock, UdpSock, sock_alloc_file, sys_bind,
};
use kobako_runtime::vfs::PollMask;
use wasmtime::component::Resource;

use super::MAX_READ_SIZE_ALLOC;
use super::bindings::wasi::sockets::network::{
    self, ErrorCode, IpAddress, IpAddressFamily, IpSocketAddress, Ipv4SocketAddress,
    Ipv6SocketAddress,
};
use super::bindings::wasi::sockets::tcp::{self, ShutdownType};
use super::bindings::wasi::sockets::udp::{self, IncomingDatagram, OutgoingDatagram};
use super::bindings::wasi::sockets::{
    instance_network, ip_name_lookup, tcp_create_socket, udp_create_socket,
};
use super::error::SocketError;
use super::io::{self, Error, InputStream, OutputStream, Pollable, SharedFile, SocketFile, Stream};
use super::to_nanos;
use crate::invocation::Invocation;

/// A UDP socket, its file made as the socket is, and where WASI's state
/// machine has walked it.
pub struct UdpSocket {
    pub(crate) socket: SocketFile<UdpSock>,
    pub(crate) state: UdpState,
}

/// The steps of a UDP socket only WASI has: its bind starts and finishes
/// apart. Streaming once bound leaves a bind under way standing, as
/// wasmtime keeps its in-progress bind apart from its streams.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum UdpState {
    Unbound,
    Binding,
    Bound,
}

impl UdpState {
    /// Whether a bind began, which binds a UDP socket at once, so wasmtime's
    /// `is_bound` reads it bound before `finish-bind`.
    pub(crate) fn is_bound(&self) -> bool {
        !matches!(self, UdpState::Unbound)
    }
}

/// The one network a Sandbox's Grants make, as `instance-network` hands it
/// out.
pub struct Network;

/// A lookup, the file made for it as it starts, and how many of its
/// addresses were handed out.
pub struct ResolveAddressStream {
    pub(crate) lookup: Arc<NameLookup>,
    pub(crate) file: SharedFile,
    pub(crate) handed: usize,
}

/// An incoming datagram stream and the peer it was made with, the only one
/// whose datagrams it hands out, as wasmtime keeps a stream's connected
/// address.
pub struct IncomingDatagramStream {
    pub(crate) socket: SocketFile<UdpSock>,
    pub(crate) peer: Option<SocketAddr>,
}

/// An outgoing datagram stream, and how many datagrams its last `check-send`
/// permitted, as wasmtime keeps the permit a send spends.
pub struct OutgoingDatagramStream {
    pub(crate) socket: SocketFile<UdpSock>,
    pub(crate) permit: u64,
}

/// A TCP socket, its file made as the socket is, and where WASI's state
/// machine has walked it.
pub struct TcpSocket {
    pub(crate) socket: SocketFile<TcpSock>,
    pub(crate) state: TcpState,
    /// The end of the input stream a connect hands out, which a shutdown of
    /// the receiving side sets.
    pub(crate) input_closed: Arc<AtomicBool>,
}

/// The steps of a TCP socket only WASI has: its streams are handed out once
/// `finish-connect` sees the connect land.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TcpState {
    Unbound,
    Binding,
    Bound,
    Connecting,
    /// A connect that failed as it began, its error kept for `finish-connect`
    /// to answer, as wasmtime's connecting future resolves to it.
    ConnectFailed(ErrorCode),
    Connected,
    /// A connect that failed with its error, after which the socket takes no
    /// other, as `tcp.wit` closes it.
    Closed(ErrorCode),
}

impl TcpState {
    /// Whether a bind or a connect is under way, a failed connect's error
    /// not yet answered, as wasmtime keeps one `in_progress_operation`.
    pub(crate) fn is_in_progress(self) -> bool {
        matches!(
            self,
            Self::Binding | Self::Connecting | Self::ConnectFailed(_)
        )
    }

    /// Whether a socket option may be read or set now: as wasmtime's, a
    /// socket connecting answers `invalid-state`, and one whose connect
    /// failed answers its error.
    pub(crate) fn ensure_takes_options(self) -> Result<(), ErrorCode> {
        match self {
            Self::Connecting | Self::ConnectFailed(_) => Err(ErrorCode::InvalidState),
            Self::Closed(code) => Err(code),
            Self::Unbound | Self::Binding | Self::Bound | Self::Connected => Ok(()),
        }
    }
}

const NANOS_PER_SEC: u64 = 1_000_000_000;

/// A keepalive time in whole seconds, a part of one rounding up as rustix's
/// `duration_to_secs` does for wasmtime, clamped to 1 through `max`, the
/// runtime's ceiling; zero has none, as WIT answers it `invalid-argument`.
pub(crate) fn to_keepalive_secs(nanos: u64, max: u32) -> Option<u32> {
    let secs = nanos.div_ceil(NANOS_PER_SEC).clamp(1, u64::from(max));
    (nanos != 0).then(|| u32::try_from(secs).expect("clamped within u32"))
}

/// The size a guest asked for, as a socket's queue holds twice it; wasmtime
/// halves Linux's answer the same way.
pub(crate) fn to_asked_size(size: u32) -> u64 {
    u64::from(size / 2)
}

/// The hop limit an `IP_TTL` read answers, which the runtime keeps within a
/// byte.
pub(crate) fn to_hop_limit(ttl: u32) -> u8 {
    u8::try_from(ttl).expect("the runtime keeps a hop limit within a byte")
}

/// A buffer size a set takes; zero has none, as WIT answers it
/// `invalid-argument`.
pub(crate) fn to_buffer_size(value: u64) -> Option<u32> {
    (value != 0).then(|| u32::try_from(value).unwrap_or(u32::MAX))
}

/// The address the guest named for a socket of `family`, once it is of that
/// family, as wasmtime's `is_valid_address_family` asks: an IPv6 socket takes
/// no IPv4-mapped address and no deprecated IPv4-compatible one, which `::`
/// and `::1` are not, and an address of the other family has no answer.
pub(crate) fn to_socket_addr(
    addr: &IpSocketAddress,
    family: IpAddressFamily,
) -> Option<SocketAddr> {
    match (family, addr) {
        (
            IpAddressFamily::Ipv4,
            IpSocketAddress::Ipv4(Ipv4SocketAddress {
                port,
                address: (a, b, c, d),
            }),
        ) => Some(SocketAddr::V4(SocketAddrV4::new(
            Ipv4Addr::new(*a, *b, *c, *d),
            *port,
        ))),
        (
            IpAddressFamily::Ipv6,
            IpSocketAddress::Ipv6(Ipv6SocketAddress {
                port,
                flow_info,
                address: (a, b, c, d, e, f, g, h),
                scope_id,
            }),
        ) => {
            let ip = Ipv6Addr::new(*a, *b, *c, *d, *e, *f, *g, *h);
            let embeds_ipv4 = ip.to_ipv4_mapped().is_some()
                || (matches!(ip.segments(), [0, 0, 0, 0, 0, 0, _, _])
                    && ip != Ipv6Addr::UNSPECIFIED
                    && ip != Ipv6Addr::LOCALHOST);
            (!embeds_ipv4)
                .then(|| SocketAddr::V6(SocketAddrV6::new(ip, *port, *flow_info, *scope_id)))
        }
        _ => None,
    }
}

/// Whether a TCP socket may bind or connect to `addr`, as wasmtime's
/// `is_valid_unicast_address` asks only of TCP: no multicast and no broadcast
/// address.
pub(crate) fn is_valid_unicast_address(addr: SocketAddr) -> bool {
    match addr {
        SocketAddr::V4(v4) => !v4.ip().is_multicast() && !v4.ip().is_broadcast(),
        SocketAddr::V6(v6) => !v6.ip().is_multicast(),
    }
}

/// The peer the guest named, if it may be reached, as wasmtime's
/// `is_valid_remote_address` asks: neither unspecified nor at port 0.
pub(crate) fn to_remote_addr(
    addr: &IpSocketAddress,
    family: IpAddressFamily,
) -> Option<SocketAddr> {
    to_socket_addr(addr, family).filter(|addr| !addr.ip().is_unspecified() && addr.port() != 0)
}

/// `ip` as the guest reads it.
impl From<IpAddr> for IpAddress {
    fn from(ip: IpAddr) -> Self {
        match ip {
            IpAddr::V4(v4) => Self::Ipv4(v4.octets().into()),
            IpAddr::V6(v6) => Self::Ipv6(v6.segments().into()),
        }
    }
}

/// `addr` as the guest reads it.
impl From<SocketAddr> for IpSocketAddress {
    fn from(addr: SocketAddr) -> Self {
        match addr {
            SocketAddr::V4(v4) => Self::Ipv4(Ipv4SocketAddress {
                port: v4.port(),
                address: v4.ip().octets().into(),
            }),
            SocketAddr::V6(v6) => Self::Ipv6(Ipv6SocketAddress {
                port: v6.port(),
                flow_info: v6.flowinfo(),
                address: v6.ip().segments().into(),
                scope_id: v6.scope_id(),
            }),
        }
    }
}

/// The error code a lookup's failure answers, as `ip-name-lookup` names
/// each `EAI_` code.
impl From<LookupError> for ErrorCode {
    fn from(err: LookupError) -> Self {
        match err {
            LookupError::InvalidName => Self::InvalidArgument,
            LookupError::NoName => Self::NameUnresolvable,
            LookupError::Again => Self::TemporaryResolverFailure,
            _ => Self::PermanentResolverFailure,
        }
    }
}

/// The error code a failure's POSIX name maps to.
impl From<&Errno> for ErrorCode {
    fn from(err: &Errno) -> Self {
        match err {
            Errno::PermissionDenied | Errno::NotPermitted => Self::AccessDenied,
            Errno::Unsupported | Errno::AddressFamilyNotSupported | Errno::ProtocolNotAvailable => {
                Self::NotSupported
            }
            Errno::InvalidInput => Self::InvalidArgument,
            Errno::OutOfMemory | Errno::NoBufferSpace => Self::OutOfMemory,
            Errno::TimedOut => Self::Timeout,
            Errno::WouldBlock => Self::WouldBlock,
            Errno::TooManyOpenFiles | Errno::TooManyOpenFilesInSystem => Self::NewSocketLimit,
            Errno::AddressNotAvailable => Self::AddressNotBindable,
            Errno::AddressInUse => Self::AddressInUse,
            Errno::HostUnreachable
            | Errno::HostDown
            | Errno::NetworkUnreachable
            | Errno::NetworkDown
            | Errno::MachineNotOnNetwork => Self::RemoteUnreachable,
            Errno::ConnectionRefused => Self::ConnectionRefused,
            Errno::ConnectionReset => Self::ConnectionReset,
            Errno::ConnectionAborted => Self::ConnectionAborted,
            Errno::NotConnected | Errno::AlreadyConnected | Errno::DestinationAddressRequired => {
                Self::InvalidState
            }
            Errno::MessageTooLong => Self::DatagramTooLarge,
            // WASI 0.2 names no broken pipe, so EPIPE answers `unknown`, as
            // wasmtime-wasi's preview2 does.
            _ => Self::Unknown,
        }
    }
}

/// The most datagrams one `receive` answers and one `check-send` permits, as
/// wasmtime-wasi's.
const MAX_DATAGRAMS: usize = 16;

/// Where a socket stands for a bind, as each protocol reads its own state.
#[derive(Clone, Copy)]
enum BindStanding {
    Unbound,
    /// A bind or a connect is under way.
    Busy,
    /// Bound, connected, or closed.
    Settled,
}

impl Invocation {
    /// What `opt` reads of the TCP socket `this`, in a state that takes an
    /// option.
    fn tcp_option(&mut self, this: &Resource<TcpSocket>, opt: SockOpt) -> Result<u32, SocketError> {
        let socket = self.tcp_mut(this)?;
        socket.state.ensure_takes_options()?;
        Ok(socket.socket.sock.getsockopt(opt)?)
    }

    /// Set `opt` of the TCP socket `this` to `value`, in a state that takes
    /// an option.
    fn set_tcp_option(
        &mut self,
        this: &Resource<TcpSocket>,
        opt: SockOpt,
        value: u32,
    ) -> Result<(), SocketError> {
        let socket = self.tcp_mut(this)?;
        socket.state.ensure_takes_options()?;
        Ok(socket.socket.sock.setsockopt(opt, value)?)
    }

    /// Set the buffer size `opt` of the TCP socket `this` to `value`; a
    /// socket that takes no option answers before zero does, as wasmtime
    /// reads the socket before the size.
    fn set_tcp_buffer_size(
        &mut self,
        this: &Resource<TcpSocket>,
        opt: SockOpt,
        value: u64,
    ) -> Result<(), SocketError> {
        let socket = self.tcp_mut(this)?;
        socket.state.ensure_takes_options()?;
        let bytes = to_buffer_size(value).ok_or(ErrorCode::InvalidArgument)?;
        Ok(socket.socket.sock.setsockopt(opt, bytes)?)
    }

    /// What `opt` reads of the UDP socket `this`, which takes an option in
    /// any state, as wasmtime's does.
    fn udp_option(&mut self, this: &Resource<UdpSocket>, opt: SockOpt) -> Result<u32, SocketError> {
        Ok(self.udp_mut(this)?.socket.sock.getsockopt(opt)?)
    }

    /// Set `opt` of the UDP socket `this` to `value`.
    fn set_udp_option(
        &mut self,
        this: &Resource<UdpSocket>,
        opt: SockOpt,
        value: u32,
    ) -> Result<(), SocketError> {
        Ok(self.udp_mut(this)?.socket.sock.setsockopt(opt, value)?)
    }

    /// A socket `create` makes in the Invocation's network, with its file,
    /// handed out as the handle `resource` takes, as `__sys_socket` makes one.
    /// With no network it is `access-denied`, as wasmtime-wasi's host with
    /// sockets disallowed answers; past the open file limit
    /// `new-socket-limit`, once the socket was made, as wasmtime pushes the
    /// socket it made.
    fn create_socket<S: ProtoOps + 'static, T: Any + Send>(
        &mut self,
        family: IpAddressFamily,
        create: impl FnOnce(&Namespace, AddressFamily) -> Result<Arc<S>, Errno>,
        resource: impl FnOnce(SocketFile<S>) -> T,
    ) -> Result<Resource<T>, SocketError> {
        if self.wasi().net_ns().is_none() {
            return Err(ErrorCode::AccessDenied.into());
        }
        let cred = self.wasi().cred().clone();
        let address_family = match family {
            IpAddressFamily::Ipv4 => AddressFamily::Inet,
            IpAddressFamily::Ipv6 => AddressFamily::Inet6,
        };
        let sock = create(&self.wasi().joined_net_ns().namespace, address_family)?;
        let Some(room) = self.wasi().table().reserve_producer() else {
            return Err(ErrorCode::NewSocketLimit.into());
        };
        let socket = SocketFile::new(sock.clone(), family, sock_alloc_file(sock, &cred));
        Ok(self.table_mut().install(room, resource(socket)))
    }

    /// Start a bind of `sock`, standing at `standing`, to `local_address`, as
    /// both sockets' `start-bind` do in wasmtime's order, the network handle
    /// checked as it was lifted: a bind or connect under way, then any other
    /// state, then the address as WASI takes it for a socket of `family` and
    /// the protocol finds `is_valid`, through the socket hooks to the socket's
    /// own bind.
    fn start_bind(
        &mut self,
        sock: &dyn ProtoOps,
        family: IpAddressFamily,
        local_address: &IpSocketAddress,
        standing: BindStanding,
        is_valid: fn(SocketAddr) -> bool,
    ) -> Result<(), SocketError> {
        match standing {
            BindStanding::Unbound => {}
            BindStanding::Busy => return Err(ErrorCode::ConcurrencyConflict.into()),
            BindStanding::Settled => return Err(ErrorCode::InvalidState.into()),
        }
        let addr = to_socket_addr(local_address, family)
            .filter(|addr| is_valid(*addr))
            .ok_or(ErrorCode::InvalidArgument)?;
        let cred = self.wasi().cred().clone();
        Ok(sys_bind(
            &self.wasi().joined_net_ns().namespace,
            &cred,
            sock,
            addr,
        )?)
    }

    fn tcp_mut(&mut self, handle: &Resource<TcpSocket>) -> wasmtime::Result<&mut TcpSocket> {
        self.table_mut().get_mut(handle)
    }

    fn udp_mut(&mut self, handle: &Resource<UdpSocket>) -> wasmtime::Result<&mut UdpSocket> {
        self.table_mut().get_mut(handle)
    }

    /// The permit an outgoing datagram stream's last `check-send` gave.
    fn permit_mut(
        &mut self,
        stream: &Resource<OutgoingDatagramStream>,
    ) -> wasmtime::Result<&mut u64> {
        Ok(&mut self.table_mut().get_mut(stream)?.permit)
    }
}

impl network::Host for Invocation {
    fn convert_error_code(&mut self, err: SocketError) -> wasmtime::Result<ErrorCode> {
        err.downcast()
    }

    /// The error code a stream's failure maps to, as a socket call's would,
    /// so the guest reads it without parsing `to-debug-string`.
    fn network_error_code(&mut self, err: Resource<Error>) -> wasmtime::Result<Option<ErrorCode>> {
        let err = &self.table_mut().get(&err)?.0;
        Ok(Some(err.into()))
    }
}

impl network::HostNetwork for Invocation {
    fn drop(&mut self, handle: Resource<Network>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }
}

impl instance_network::Host for Invocation {
    fn instance_network(&mut self) -> wasmtime::Result<Resource<Network>> {
        self.table_mut().push(Network)
    }
}

impl ip_name_lookup::Host for Invocation {
    /// A lookup of `name`, answered through the stream it hands out. Without an
    /// egress Grant no resolver answers, as WASI's `permanent-resolver-failure`
    /// says of a host without one.
    fn resolve_addresses(
        &mut self,
        _network: Resource<Network>,
        name: String,
    ) -> Result<Resource<ResolveAddressStream>, SocketError> {
        if self.wasi().net_ns().is_none() {
            return Err(ErrorCode::PermanentResolverFailure.into());
        }
        let Some(room) = self.wasi().table().reserve_producer() else {
            return Err(ErrorCode::NewSocketLimit.into());
        };
        let lookup = self.wasi().resolve(&name).map_err(ErrorCode::from)?;
        let file = lookup.alloc_file(self.wasi().cred());
        Ok(self.table_mut().install(
            room,
            ResolveAddressStream {
                lookup,
                file: Arc::new(Mutex::new(file)),
                handed: 0,
            },
        ))
    }
}

impl ip_name_lookup::HostResolveAddressStream for Invocation {
    /// The name's virtual addresses one by one, in the order its lookup
    /// answered, then the end; a lookup still under way answers
    /// `would-block`.
    fn resolve_next_address(
        &mut self,
        this: Resource<ResolveAddressStream>,
    ) -> Result<Option<IpAddress>, SocketError> {
        let stream = self.table_mut().get(&this)?;
        let (lookup, handed) = (stream.lookup.clone(), stream.handed);
        let all = match self
            .wasi()
            .joined_net_ns()
            .nameserver
            .alloc_virtual_addresses(&lookup)
        {
            None => return Err(ErrorCode::WouldBlock.into()),
            Some(answer) => answer.map_err(ErrorCode::from)?,
        };
        let Some(at) = all.get(handed) else {
            return Ok(None);
        };
        self.table_mut().get_mut(&this)?.handed = handed + 1;
        Ok(Some((*at).into()))
    }

    fn subscribe(
        &mut self,
        this: Resource<ResolveAddressStream>,
    ) -> wasmtime::Result<Resource<Pollable>> {
        let file = self.table_mut().get(&this)?.file.clone();
        self.subscribe_file(file, PollMask::IN, &this)
    }

    fn drop(&mut self, handle: Resource<ResolveAddressStream>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }
}

impl tcp_create_socket::Host for Invocation {
    /// Without an egress Grant no socket is made, answered `access-denied` as
    /// wasmtime-wasi's host with sockets disallowed answers; a family the
    /// runtime makes no socket of answers `not-supported`.
    fn create_tcp_socket(
        &mut self,
        address_family: IpAddressFamily,
    ) -> Result<Resource<TcpSocket>, SocketError> {
        self.create_socket(address_family, TcpSock::create, |socket| TcpSocket {
            socket,
            state: TcpState::Unbound,
            input_closed: Arc::default(),
        })
    }
}

impl tcp::Host for Invocation {}

impl tcp::HostTcpSocket for Invocation {
    /// The family the socket was made for, as Linux's `SO_DOMAIN` reads it.
    fn address_family(&mut self, this: Resource<TcpSocket>) -> wasmtime::Result<IpAddressFamily> {
        Ok(self.table_mut().get(&this)?.socket.family)
    }

    /// A bind the socket hooks pass, as `tcp-socket.start-bind` asks; the
    /// host socket takes its own address as it connects, so a bind settles
    /// at once.
    fn start_bind(
        &mut self,
        this: Resource<TcpSocket>,
        _network: Resource<Network>,
        local_address: IpSocketAddress,
    ) -> Result<(), SocketError> {
        let socket = self.tcp_mut(&this)?;
        let standing = match socket.state {
            TcpState::Unbound => BindStanding::Unbound,
            state if state.is_in_progress() => BindStanding::Busy,
            _ => BindStanding::Settled,
        };
        let (sock, family) = (socket.socket.sock.clone(), socket.socket.family);
        self.start_bind(
            sock.as_ref(),
            family,
            &local_address,
            standing,
            is_valid_unicast_address,
        )?;
        self.tcp_mut(&this)?.state = TcpState::Binding;
        Ok(())
    }

    fn finish_bind(&mut self, this: Resource<TcpSocket>) -> Result<(), SocketError> {
        let socket = self.tcp_mut(&this)?;
        if socket.state != TcpState::Binding {
            return Err(ErrorCode::NotInProgress.into());
        }
        socket.state = TcpState::Bound;
        Ok(())
    }

    /// A connect passes the Invocation's namespace on what the guest named,
    /// which dials that exact address without blocking, so this answers at
    /// once.
    fn start_connect(
        &mut self,
        this: Resource<TcpSocket>,
        _network: Resource<Network>,
        remote_address: IpSocketAddress,
    ) -> Result<(), SocketError> {
        let socket = self.tcp_mut(&this)?;
        match socket.state {
            TcpState::Unbound | TcpState::Bound => {}
            state if state.is_in_progress() => return Err(ErrorCode::ConcurrencyConflict.into()),
            _ => return Err(ErrorCode::InvalidState.into()),
        }
        let sock = socket.socket.sock.clone();
        let addr = to_remote_addr(&remote_address, socket.socket.family)
            .filter(|addr| is_valid_unicast_address(*addr))
            .ok_or(ErrorCode::InvalidArgument)?;
        // Past the address's own checks the attempt is under way, so its
        // failure waits for `finish-connect`, as wasmtime's connecting future
        // checks permission and dials, and then closes the socket. A full
        // connection count is refused at once, as `would-block` from
        // `finish-connect` would read as a connect still under way.
        self.tcp_mut(&this)?.state = match self.wasi().connect(sock.as_ref(), Some(addr)) {
            Ok(()) => TcpState::Connecting,
            Err(Errno::WouldBlock) => {
                self.tcp_mut(&this)?.state = TcpState::Closed(ErrorCode::WouldBlock);
                return Err(ErrorCode::WouldBlock.into());
            }
            Err(err) => TcpState::ConnectFailed((&err).into()),
        };
        Ok(())
    }

    /// The streams of a connect that landed, as WASI hands them out once; one
    /// still under way answers `would-block`, and a failed one closes the
    /// socket.
    fn finish_connect(
        &mut self,
        this: Resource<TcpSocket>,
    ) -> Result<(Resource<InputStream>, Resource<OutputStream>), SocketError> {
        let socket = self.tcp_mut(&this)?;
        let outcome = match socket.state {
            TcpState::Connecting => socket.socket.sock.take_connect_outcome(),
            TcpState::ConnectFailed(code) => {
                socket.state = TcpState::Closed(code);
                return Err(code.into());
            }
            _ => return Err(ErrorCode::NotInProgress.into()),
        };
        let (socket, input_closed) = (socket.socket.clone(), socket.input_closed.clone());
        match outcome {
            Ok(()) => {
                self.tcp_mut(&this)?.state = TcpState::Connected;
                let stream = Stream::Socket(socket);
                let input = self.table_mut().push_child(
                    io::InputStream::with_closed(stream.clone(), input_closed),
                    &this,
                )?;
                let output = self
                    .table_mut()
                    .push_child(io::OutputStream::new(stream), &this)?;
                Ok((input, output))
            }
            Err(Errno::WouldBlock) => Err(ErrorCode::WouldBlock.into()),
            Err(err) => {
                let code = ErrorCode::from(&err);
                self.tcp_mut(&this)?.state = TcpState::Closed(code);
                Err(code.into())
            }
        }
    }

    /// A Sandbox reaches its peers only outward, so no socket listens: every
    /// listen is refused, as a WASI host denies what its policy forbids.
    fn start_listen(&mut self, this: Resource<TcpSocket>) -> Result<(), SocketError> {
        self.tcp_mut(&this)?;
        Err(ErrorCode::AccessDenied.into())
    }

    /// No listen ever starts, so none is in progress to finish.
    fn finish_listen(&mut self, this: Resource<TcpSocket>) -> Result<(), SocketError> {
        self.tcp_mut(&this)?;
        Err(ErrorCode::NotInProgress.into())
    }

    /// No socket listens, so none accepts, as `tcp.wit` answers a socket not
    /// in the listening state.
    fn accept(
        &mut self,
        this: Resource<TcpSocket>,
    ) -> Result<
        (
            Resource<TcpSocket>,
            Resource<InputStream>,
            Resource<OutputStream>,
        ),
        SocketError,
    > {
        self.tcp_mut(&this)?;
        Err(ErrorCode::InvalidState.into())
    }

    fn is_listening(&mut self, this: Resource<TcpSocket>) -> wasmtime::Result<bool> {
        self.tcp_mut(&this).map(|_| false)
    }

    /// A backlog is taken ahead of a listen: zero is refused, and so is a
    /// socket connecting or connected, the states `tcp.wit` refuses. No socket
    /// listens, so it changes nothing.
    fn set_listen_backlog_size(
        &mut self,
        this: Resource<TcpSocket>,
        value: u64,
    ) -> Result<(), SocketError> {
        let socket = self.tcp_mut(&this)?;
        match (value, socket.state) {
            (0, _) => Err(ErrorCode::InvalidArgument.into()),
            (_, TcpState::Unbound | TcpState::Binding | TcpState::Bound) => Ok(()),
            (_, TcpState::Closed(code)) => Err(code.into()),
            _ => Err(ErrorCode::InvalidState.into()),
        }
    }

    /// Waits on a connect under way whenever it is polled, and is ready
    /// otherwise, as wasmtime's socket pollable waits only on an operation in
    /// progress.
    fn subscribe(&mut self, this: Resource<TcpSocket>) -> wasmtime::Result<Resource<Pollable>> {
        let socket = self.tcp_mut(&this)?.socket.clone();
        self.table_mut()
            .push_child(io::Pollable::TcpSocket(socket), &this)
    }

    fn shutdown(
        &mut self,
        this: Resource<TcpSocket>,
        shutdown_type: ShutdownType,
    ) -> Result<(), SocketError> {
        let socket = self.tcp_mut(&this)?;
        if socket.state != TcpState::Connected {
            return Err(ErrorCode::InvalidState.into());
        }
        let how = match shutdown_type {
            ShutdownType::Receive => Shutdown::Read,
            ShutdownType::Send => Shutdown::Write,
            ShutdownType::Both => Shutdown::Both,
        };
        // `tcp.wit` closes the input stream and drops what it still queued,
        // where Linux's `SHUT_RD` keeps reading what arrived.
        if how != Shutdown::Write {
            socket.input_closed.store(true, Ordering::Release);
        }
        Ok(socket.socket.sock.shutdown(how)?)
    }

    /// The guest's own end once connected, at the virtual port the namespace
    /// gave it, and the unspecified end it bound before that. As wasmtime's,
    /// a socket unbound or still connecting answers `invalid-state`, and one
    /// whose connect failed answers its error.
    fn local_address(&mut self, this: Resource<TcpSocket>) -> Result<IpSocketAddress, SocketError> {
        let socket = self.tcp_mut(&this)?;
        match socket.state {
            TcpState::Connected | TcpState::Binding | TcpState::Bound => {
                Ok(socket.socket.sock.getname(false)?.into())
            }
            TcpState::Closed(code) => Err(code.into()),
            TcpState::Unbound | TcpState::Connecting | TcpState::ConnectFailed(_) => {
                Err(ErrorCode::InvalidState.into())
            }
        }
    }

    /// The peer as the guest named it.
    fn remote_address(
        &mut self,
        this: Resource<TcpSocket>,
    ) -> Result<IpSocketAddress, SocketError> {
        let socket = self.tcp_mut(&this)?;
        match (socket.state, socket.socket.sock.getname(true)) {
            (TcpState::Connected, Ok(peer)) => Ok(peer.into()),
            (TcpState::Closed(code), _) => Err(code.into()),
            _ => Err(ErrorCode::InvalidState.into()),
        }
    }

    /// Whether the socket sends keepalive probes, from the socket's own
    /// setting.
    fn keep_alive_enabled(&mut self, this: Resource<TcpSocket>) -> Result<bool, SocketError> {
        Ok(self.tcp_option(&this, SockOpt::KeepAlive)? != 0)
    }

    fn set_keep_alive_enabled(
        &mut self,
        this: Resource<TcpSocket>,
        value: bool,
    ) -> Result<(), SocketError> {
        self.set_tcp_option(&this, SockOpt::KeepAlive, u32::from(value))
    }

    fn keep_alive_idle_time(&mut self, this: Resource<TcpSocket>) -> Result<u64, SocketError> {
        let secs = self.tcp_option(&this, SockOpt::KeepIdle)?;
        Ok(to_nanos(Duration::from_secs(u64::from(secs))))
    }

    /// As wasmtime's, zero answers `invalid-argument` and any other time is
    /// clamped to what Linux takes.
    fn set_keep_alive_idle_time(
        &mut self,
        this: Resource<TcpSocket>,
        value: u64,
    ) -> Result<(), SocketError> {
        let secs = to_keepalive_secs(value, MAX_TCP_KEEPIDLE).ok_or(ErrorCode::InvalidArgument)?;
        self.set_tcp_option(&this, SockOpt::KeepIdle, secs)
    }

    fn keep_alive_interval(&mut self, this: Resource<TcpSocket>) -> Result<u64, SocketError> {
        let secs = self.tcp_option(&this, SockOpt::KeepIntvl)?;
        Ok(to_nanos(Duration::from_secs(u64::from(secs))))
    }

    fn set_keep_alive_interval(
        &mut self,
        this: Resource<TcpSocket>,
        value: u64,
    ) -> Result<(), SocketError> {
        let secs = to_keepalive_secs(value, MAX_TCP_KEEPINTVL).ok_or(ErrorCode::InvalidArgument)?;
        self.set_tcp_option(&this, SockOpt::KeepIntvl, secs)
    }

    fn keep_alive_count(&mut self, this: Resource<TcpSocket>) -> Result<u32, SocketError> {
        self.tcp_option(&this, SockOpt::KeepCnt)
    }

    /// As wasmtime's, zero answers `invalid-argument` and any other count is
    /// clamped to Linux's ceiling.
    fn set_keep_alive_count(
        &mut self,
        this: Resource<TcpSocket>,
        value: u32,
    ) -> Result<(), SocketError> {
        if value == 0 {
            return Err(ErrorCode::InvalidArgument.into());
        }
        self.set_tcp_option(&this, SockOpt::KeepCnt, value.min(MAX_TCP_KEEPCNT))
    }

    /// Half what the receive queue holds, as wasmtime answers it on Linux,
    /// so a guest reads back about the size it asked for.
    fn receive_buffer_size(&mut self, this: Resource<TcpSocket>) -> Result<u64, SocketError> {
        Ok(to_asked_size(self.tcp_option(&this, SockOpt::RcvBuf)?))
    }

    fn set_receive_buffer_size(
        &mut self,
        this: Resource<TcpSocket>,
        value: u64,
    ) -> Result<(), SocketError> {
        self.set_tcp_buffer_size(&this, SockOpt::RcvBuf, value)
    }

    fn send_buffer_size(&mut self, this: Resource<TcpSocket>) -> Result<u64, SocketError> {
        Ok(to_asked_size(self.tcp_option(&this, SockOpt::SndBuf)?))
    }

    fn set_send_buffer_size(
        &mut self,
        this: Resource<TcpSocket>,
        value: u64,
    ) -> Result<(), SocketError> {
        self.set_tcp_buffer_size(&this, SockOpt::SndBuf, value)
    }

    fn hop_limit(&mut self, this: Resource<TcpSocket>) -> Result<u8, SocketError> {
        Ok(to_hop_limit(self.tcp_option(&this, SockOpt::Ttl)?))
    }

    /// Zero answers `invalid-argument`, as the runtime refuses it.
    fn set_hop_limit(&mut self, this: Resource<TcpSocket>, value: u8) -> Result<(), SocketError> {
        self.set_tcp_option(&this, SockOpt::Ttl, u32::from(value))
    }

    fn drop(&mut self, handle: Resource<TcpSocket>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }
}

impl udp_create_socket::Host for Invocation {
    /// Made as a TCP socket's creation makes one.
    fn create_udp_socket(
        &mut self,
        address_family: IpAddressFamily,
    ) -> Result<Resource<UdpSocket>, SocketError> {
        self.create_socket(address_family, UdpSock::create, |socket| UdpSocket {
            socket,
            state: UdpState::Unbound,
        })
    }
}

impl udp::Host for Invocation {}

impl udp::HostUdpSocket for Invocation {
    /// The family the socket was made for, as Linux's `SO_DOMAIN` reads it.
    fn address_family(&mut self, this: Resource<UdpSocket>) -> wasmtime::Result<IpAddressFamily> {
        Ok(self.table_mut().get(&this)?.socket.family)
    }

    /// The guest only sends to a peer it names, so the one bind it makes is
    /// the implicit one, to any address on an ephemeral port; any other is
    /// refused, as Landlock's `BIND_*` rights refuse one.
    fn start_bind(
        &mut self,
        this: Resource<UdpSocket>,
        _network: Resource<Network>,
        local_address: IpSocketAddress,
    ) -> Result<(), SocketError> {
        let socket = self.udp_mut(&this)?;
        let standing = match socket.state {
            UdpState::Unbound => BindStanding::Unbound,
            UdpState::Binding => BindStanding::Busy,
            _ => BindStanding::Settled,
        };
        let (sock, family) = (socket.socket.sock.clone(), socket.socket.family);
        // UDP binds any address WASI takes, as wasmtime asks UDP of its family
        // alone; the socket hooks refuse all but the implicit one.
        self.start_bind(sock.as_ref(), family, &local_address, standing, |_| true)?;
        self.udp_mut(&this)?.state = UdpState::Binding;
        Ok(())
    }

    fn finish_bind(&mut self, this: Resource<UdpSocket>) -> Result<(), SocketError> {
        let socket = self.udp_mut(&this)?;
        if socket.state != UdpState::Binding {
            return Err(ErrorCode::NotInProgress.into());
        }
        socket.state = UdpState::Bound;
        Ok(())
    }

    /// The guest's own end, once bound, at the virtual port the namespace gave
    /// it as it connected; an unbound socket answers `invalid-state`, as
    /// wasmtime's.
    fn local_address(&mut self, this: Resource<UdpSocket>) -> Result<IpSocketAddress, SocketError> {
        let socket = self.udp_mut(&this)?;
        if !socket.state.is_bound() {
            return Err(ErrorCode::InvalidState.into());
        }
        Ok(socket.socket.sock.getname(false)?.into())
    }

    /// The peer the socket's streams reach; a socket streaming with none
    /// answers `invalid-state`, as wasmtime's answers one not connected.
    fn remote_address(
        &mut self,
        this: Resource<UdpSocket>,
    ) -> Result<IpSocketAddress, SocketError> {
        let socket = self.udp_mut(&this)?;
        match socket.socket.sock.getname(true) {
            Ok(peer) if socket.state.is_bound() => Ok(peer.into()),
            _ => Err(ErrorCode::InvalidState.into()),
        }
    }

    /// The hop limit, from the socket's own setting; a UDP socket takes an
    /// option in any state, as wasmtime's does.
    fn unicast_hop_limit(&mut self, this: Resource<UdpSocket>) -> Result<u8, SocketError> {
        Ok(to_hop_limit(self.udp_option(&this, SockOpt::Ttl)?))
    }

    fn set_unicast_hop_limit(
        &mut self,
        this: Resource<UdpSocket>,
        value: u8,
    ) -> Result<(), SocketError> {
        self.set_udp_option(&this, SockOpt::Ttl, u32::from(value))
    }

    fn receive_buffer_size(&mut self, this: Resource<UdpSocket>) -> Result<u64, SocketError> {
        Ok(to_asked_size(self.udp_option(&this, SockOpt::RcvBuf)?))
    }

    fn set_receive_buffer_size(
        &mut self,
        this: Resource<UdpSocket>,
        value: u64,
    ) -> Result<(), SocketError> {
        let bytes = to_buffer_size(value).ok_or(ErrorCode::InvalidArgument)?;
        self.set_udp_option(&this, SockOpt::RcvBuf, bytes)
    }

    fn send_buffer_size(&mut self, this: Resource<UdpSocket>) -> Result<u64, SocketError> {
        Ok(to_asked_size(self.udp_option(&this, SockOpt::SndBuf)?))
    }

    fn set_send_buffer_size(
        &mut self,
        this: Resource<UdpSocket>,
        value: u64,
    ) -> Result<(), SocketError> {
        let bytes = to_buffer_size(value).ok_or(ErrorCode::InvalidArgument)?;
        self.set_udp_option(&this, SockOpt::SndBuf, bytes)
    }

    /// The streams to the one peer the guest names, which passes the
    /// Invocation's namespace as a connect does. A stream with no peer would
    /// send each datagram anywhere, so it is refused.
    fn stream(
        &mut self,
        this: Resource<UdpSocket>,
        remote_address: Option<IpSocketAddress>,
    ) -> Result<
        (
            Resource<IncomingDatagramStream>,
            Resource<OutgoingDatagramStream>,
        ),
        SocketError,
    > {
        let table = self.table_mut();
        if table.has_child::<IncomingDatagramStream, _>(&this)
            || table.has_child::<OutgoingDatagramStream, _>(&this)
        {
            return Err(wasmtime::Error::msg("UDP streams not dropped yet").into());
        }
        let socket = self.udp_mut(&this)?;
        if !socket.state.is_bound() {
            return Err(ErrorCode::InvalidState.into());
        }
        let socket_file = socket.socket.clone();
        let family = socket_file.family;
        let peer = match remote_address
            .as_ref()
            .map(|addr| to_remote_addr(addr, family))
        {
            Some(Some(addr)) => Some(addr),
            Some(None) => return Err(ErrorCode::InvalidArgument.into()),
            None => None,
        };
        self.wasi().connect(socket_file.sock.as_ref(), peer)?;
        let input = self.table_mut().push_child(
            IncomingDatagramStream {
                socket: socket_file.clone(),
                peer,
            },
            &this,
        )?;
        let output = self.table_mut().push_child(
            OutgoingDatagramStream {
                socket: socket_file,
                permit: 0,
            },
            &this,
        )?;
        Ok((input, output))
    }

    /// Ready at once, since a bind settles as it starts.
    fn subscribe(&mut self, this: Resource<UdpSocket>) -> wasmtime::Result<Resource<Pollable>> {
        self.table_mut().push_child(io::Pollable::Ready, &this)
    }

    fn drop(&mut self, handle: Resource<UdpSocket>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }
}

impl udp::HostIncomingDatagramStream for Invocation {
    /// Up to `max_results` datagrams the stream's peer sent, without waiting,
    /// never past `MAX_DATAGRAMS` or about `MAX_READ_SIZE_ALLOC` bytes, each
    /// datagram counting one more for its record; none yet is an empty list.
    /// One an earlier peer sent before the socket moved to this one is
    /// dropped, as wasmtime drops it: a stream is limited to the peer it was
    /// made with, where Linux's socket would still read it.
    fn receive(
        &mut self,
        this: Resource<IncomingDatagramStream>,
        max_results: u64,
    ) -> Result<Vec<IncomingDatagram>, SocketError> {
        let stream = self.table_mut().get(&this)?;
        let (socket_file, peer) = (stream.socket.clone(), stream.peer);
        let max_results =
            usize::try_from(max_results).map_or(MAX_DATAGRAMS, |max| max.min(MAX_DATAGRAMS));
        let mut datagrams = Vec::new();
        let mut sum = 0;
        while datagrams.len() < max_results && sum < MAX_READ_SIZE_ALLOC {
            match socket_file.sock.read_skb() {
                Ok((_, from)) if peer.is_some_and(|peer| peer != from) => {}
                Ok((data, from)) => {
                    sum += 1 + data.len();
                    datagrams.push(IncomingDatagram {
                        data,
                        remote_address: from.into(),
                    });
                }
                Err(Errno::WouldBlock) => break,
                Err(err) if datagrams.is_empty() => return Err(err.into()),
                Err(_) => break,
            }
        }
        Ok(datagrams)
    }

    fn subscribe(
        &mut self,
        this: Resource<IncomingDatagramStream>,
    ) -> wasmtime::Result<Resource<Pollable>> {
        let file = self.table_mut().get(&this)?.socket.shared_file();
        self.subscribe_file(file, PollMask::IN, &this)
    }

    fn drop(&mut self, handle: Resource<IncomingDatagramStream>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }
}

impl udp::HostOutgoingDatagramStream for Invocation {
    /// `MAX_DATAGRAMS` whenever the stream's pollable is ready, none
    /// otherwise, as wasmtime-wasi's answers both from one readiness; a
    /// pending failure permits, so the `send` it permits answers it, and a
    /// `send` stops where the queue fills.
    fn check_send(&mut self, this: Resource<OutgoingDatagramStream>) -> Result<u64, SocketError> {
        let socket_file = self.table_mut().get(&this)?.socket.clone();
        let events = socket_file.file().poll(None);
        let permitted = if events.is_ready_for(PollMask::OUT) {
            MAX_DATAGRAMS as u64
        } else {
            0
        };
        *self.permit_mut(&this)? = permitted;
        Ok(permitted)
    }

    /// The datagrams sent in order, until the queue is full; one addressed to
    /// another peer, or past what UDP carries, is refused. More than the last
    /// `check-send` permitted traps, as `udp.wit` says it must, and a send
    /// spends the permit.
    fn send(
        &mut self,
        this: Resource<OutgoingDatagramStream>,
        datagrams: Vec<OutgoingDatagram>,
    ) -> Result<u64, SocketError> {
        if datagrams.is_empty() {
            return Ok(0);
        }
        let permit = std::mem::take(self.permit_mut(&this)?);
        if datagrams.len() as u64 > permit {
            return Err(wasmtime::Error::msg(
                "the guest sent more datagrams than check-send permitted",
            )
            .into());
        }
        let socket_file = self.table_mut().get(&this)?.socket.clone();
        let mut sent = 0;
        for datagram in datagrams {
            let remote = datagram
                .remote_address
                .as_ref()
                .map(|addr| to_socket_addr(addr, socket_file.family));
            // Its size is judged before its address, as wasmtime's send asks.
            let error = if datagram.data.len() > MAX_DATAGRAM {
                Some(ErrorCode::DatagramTooLarge)
            } else if remote.is_some_and(|addr| addr != socket_file.sock.getname(true).ok()) {
                Some(ErrorCode::InvalidArgument)
            } else {
                match socket_file.file().write(&datagram.data) {
                    Ok(_) => None,
                    Err(Errno::WouldBlock) => break,
                    Err(err) => Some((&err).into()),
                }
            };
            match error {
                None => sent += 1,
                Some(code) if sent == 0 => return Err(code.into()),
                Some(_) => break,
            }
        }
        Ok(sent)
    }

    fn subscribe(
        &mut self,
        this: Resource<OutgoingDatagramStream>,
    ) -> wasmtime::Result<Resource<Pollable>> {
        let file = self.table_mut().get(&this)?.socket.shared_file();
        self.subscribe_file(file, PollMask::OUT, &this)
    }

    fn drop(&mut self, handle: Resource<OutgoingDatagramStream>) -> wasmtime::Result<()> {
        self.table_mut().delete(handle).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::super::bindings::wasi::cli::environment::Host as _;
    use super::super::bindings::wasi::clocks::monotonic_clock::Host as _;
    use super::super::bindings::wasi::filesystem::preopens::Host as _;
    use super::super::bindings::wasi::http::outgoing_handler::Host as _;
    use super::super::bindings::wasi::http::types::{
        HostFields, HostFutureIncomingResponse, HostOutgoingBody, HostOutgoingRequest, Scheme,
    };
    use super::super::bindings::wasi::io::error::HostError as _;
    use super::super::bindings::wasi::io::poll::{Host as _, HostPollable};
    use super::super::bindings::wasi::io::streams::{HostInputStream, HostOutputStream};
    use super::super::bindings::wasi::sockets::ip_name_lookup::{
        Host as _, HostResolveAddressStream,
    };
    use super::super::bindings::wasi::sockets::network::Host as _;
    use super::super::bindings::wasi::sockets::tcp::HostTcpSocket;
    use super::super::bindings::wasi::sockets::udp::{
        HostIncomingDatagramStream, HostOutgoingDatagramStream, HostUdpSocket,
    };
    use super::super::bindings::wasi::sockets::{
        instance_network::Host as _, tcp_create_socket::Host as _, udp_create_socket::Host as _,
    };
    use super::super::error::{IntoAnswer, StreamError};
    use super::super::guest::{call, grow, guest, instantiate, invocation, read, write};
    use super::super::table::{again, owned};
    use super::*;
    use crate::run_task;
    use crate::waits::MAX_WAIT;
    use kobako_runtime::egress;
    use kobako_runtime::profile::Profile;
    use kobako_runtime::sched::FatalSignal;

    // @behavior NW-009
    #[test]
    fn without_the_network_creating_a_socket_answers_access_denied() {
        let (mut store, instance) = guest(Profile::Hermetic, None);
        call::<(), ()>(&mut store, &instance, "create_ipv4", ()).expect("the call answers");
        let answer = read(&mut store, &instance, 16, 5);
        assert_eq!(
            (answer[0], answer[4]),
            (1, 1),
            "create-tcp-socket with no egress entry must answer err(access-denied)"
        );
    }

    // @behavior NW-010
    #[test]
    fn the_network_is_one_handle_the_guest_may_drop() {
        let (mut store, instance) = guest(Profile::Hermetic, None);
        let network = call::<(), (i32,)>(&mut store, &instance, "network", ()).expect("a handle");
        let first = call::<(i32,), ()>(&mut store, &instance, "drop_network", network);
        let second = call::<(i32,), ()>(&mut store, &instance, "drop_network", network);
        assert!(
            first.is_ok() && second.is_err(),
            "[resource-drop]network of the handle instance-network answered must succeed once and \
             then trap"
        );
    }

    /// A host that has given every invocation up.
    struct AbandonsCalls;

    impl kobako_runtime::DispatchHandler for AbandonsCalls {
        fn dispatch(
            &self,
            _call: kobako_transport::envelope::Call<'_>,
            _yielder: &mut dyn kobako_runtime::yielder::Yielder,
        ) -> Result<kobako_runtime::Answer, Option<kobako_runtime::Exception>> {
            Err(None)
        }

        fn abandoned(&self) -> bool {
            true
        }
    }

    // @behavior RT-354
    #[test]
    fn a_preview2_call_answered_after_the_host_gave_up_traps() {
        // A trapped instance takes no further call, so each call has its own.
        let abandoned = || {
            let (mut store, instance) = guest(Profile::Hermetic, None);
            store.data_mut().bind_on_dispatch(Arc::new(AbandonsCalls));
            (store, instance)
        };
        let (mut store, instance) = abandoned();
        let network = call::<(), (i32,)>(&mut store, &instance, "network", ()).map(drop);
        let (mut store, instance) = abandoned();
        let created = call::<(), ()>(&mut store, &instance, "create_ipv4", ());
        assert_eq!(
            (
                network.map_err(|trap| trap.root_cause().to_string()),
                created.map_err(|trap| trap.root_cause().to_string())
            ),
            (
                Err(FatalSignal::Interrupt.to_string()),
                Err(FatalSignal::Interrupt.to_string())
            ),
            "instance-network and create-tcp-socket answered after the host abandoned the \
             invocation must each trap as abandoned"
        );
    }

    // @behavior RT-353
    #[test]
    fn a_list_past_the_guests_memory_traps_before_the_host_reads_it() {
        // A trapped instance takes no further call, so each call has its own.
        let answer = |export: &str, len: i32| {
            let (mut store, instance) = guest(Profile::Hermetic, None);
            let (network,) =
                call::<(), (i32,)>(&mut store, &instance, "network", ()).expect("a handle");
            let first = if export == "poll" { 0 } else { network };
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                call::<(i32, i32), ()>(&mut store, &instance, export, (first, len))
            }))
        };
        for len in [-1, 1 << 20] {
            let (polled, resolved) = (answer("poll", len), answer("resolve", len));
            assert!(
                matches!((polled, resolved), (Ok(Err(_)), Ok(Err(_)))),
                "wasi:io/poll.poll naming {len} pollables, and resolve-addresses naming a {len}-byte \
                 name, each past one page of memory, must trap rather than panic or answer"
            );
        }
    }

    // @behavior RT-374
    #[test]
    fn lists_past_the_calls_hostcall_fuel_trap_before_the_host_answers() {
        let fuel_trap = |trap: &Result<(), String>| {
            trap.as_ref()
                .is_err_and(|trap| trap.contains("fuel allocated for hostcalls"))
        };
        let reached_host = |trap: &Result<(), String>| {
            trap.as_ref()
                .is_err_and(|trap| trap.contains("more datagrams than check-send permitted"))
        };
        let limited = [18, 2].map(|count| send_of_one_region(Some(1 << 20), count));
        let unlimited = [2400, 2].map(|count| send_of_one_region(None, count));
        assert!(
            fuel_trap(&limited[0])
                && reached_host(&limited[1])
                && fuel_trap(&unlimited[0])
                && reached_host(&unlimited[1]),
            "outgoing-datagram-stream.send of datagrams naming one 60000-byte region must trap \
             on its hostcall fuel before the host answers past a 1 MiB memory_limit, or past \
             128 MiB with none, and of two must reach the host; got {limited:?} and \
             {unlimited:?}"
        );
    }

    /// What `outgoing-datagram-stream.send` answers a guest under
    /// `memory_limit` for `count` datagrams naming the same 60000 bytes.
    fn send_of_one_region(memory_limit: Option<usize>, count: i32) -> Result<(), String> {
        let peer = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = peer.local_addr().unwrap().port();
        let endpoint = egress::Endpoint::new("127.0.0.1", port)
            .unwrap()
            .with_protocol(egress::Protocol::Udp);
        let (mut store, instance) =
            instantiate(Invocation::hermetic(Some(vec![endpoint]), |config| {
                config.limits.memory_limit = memory_limit
            }));
        let port = i32::from(port);
        let (stream,) = run_task(Some(Instant::now() + MAX_WAIT), || {
            let (network,) = call::<(), (i32,)>(&mut store, &instance, "network", ())?;
            call::<(i32, i32), (i32,)>(&mut store, &instance, "udp_stream", (network, port))
        })
        .expect("the stream is made");
        grow(&mut store, &instance, 3);
        // Each datagram's data names the same 60000 bytes at 0, so 2400 of
        // them name 144 MB while the guest holds 256 KiB.
        const RECORDS_AT: usize = 65536;
        for i in 0..2400 {
            write(
                &mut store,
                &instance,
                RECORDS_AT + i * 44 + 4,
                &60_000u32.to_le_bytes(),
            );
        }
        // No send was permitted, so a call the lift lets through traps there.
        let records = i32::try_from(RECORDS_AT).expect("an address");
        call::<(i32, i32, i32), ()>(&mut store, &instance, "send", (stream, records, count))
            .map_err(|trap| trap.root_cause().to_string())
    }

    // @behavior RT-373
    #[test]
    fn an_answer_into_a_misplaced_return_area_traps() {
        // A trapped instance takes no further call, so each area has its own.
        let answer_into = |at: Option<i32>| {
            let (mut store, instance) = guest(Profile::Hermetic, None);
            let (network,) =
                call::<(), (i32,)>(&mut store, &instance, "network", ()).expect("a handle");
            let last = i32::try_from(grow(&mut store, &instance, 0) - 4).expect("an address");
            let at = at.unwrap_or(last);
            call::<(i32, i32), ()>(&mut store, &instance, "resolve_into", (network, at))
        };
        let (misaligned, past_memory, inside) = (
            answer_into(Some(33)),
            answer_into(None),
            answer_into(Some(32)),
        );
        assert!(
            misaligned.is_err() && past_memory.is_err() && inside.is_ok(),
            "resolve-addresses answering into a return area off its 4-byte alignment, or running \
             past the guest's memory, must trap, as the Canonical ABI does, and answer into one \
             wholly inside"
        );
    }

    /// A hermetic invocation whose network reaches `port` on loopback over TCP.
    fn loopback_guest(port: u16) -> Invocation {
        network_guest(
            egress::Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_protocol(egress::Protocol::Tcp),
        )
    }

    /// A hermetic invocation whose network holds `endpoint`, or none.
    fn network_guest(endpoint: egress::Endpoint) -> Invocation {
        limited_network_guest([endpoint], None)
    }

    /// A hermetic invocation whose network holds `endpoints`, holding at most
    /// `open_file_limit` files.
    fn limited_network_guest(
        endpoints: impl IntoIterator<Item = egress::Endpoint>,
        open_file_limit: Option<usize>,
    ) -> Invocation {
        Invocation::hermetic(Some(endpoints.into_iter().collect()), |config| {
            config.limits.open_file_limit = open_file_limit
        })
    }

    // @behavior NW-030
    #[test]
    fn without_the_network_a_lookup_answers_permanent_resolver_failure() {
        let (mut store, _instance) = guest(Profile::Hermetic, None);
        let guest = store.data_mut();
        let network = guest.instance_network().unwrap();
        assert!(
            matches!(
                guest
                    .resolve_addresses(again(&network), "example.com".to_string())
                    .into_answer(),
                Ok(Err(ErrorCode::PermanentResolverFailure))
            ),
            "resolve-addresses with no egress entry must answer permanent-resolver-failure"
        );
    }

    // @behavior NW-197
    #[test]
    fn a_name_no_url_host_spells_is_refused_as_an_invalid_argument() {
        let mut guest = network_guest(egress::Endpoint::new("*.example.com", 443).unwrap());
        let network = guest.instance_network().unwrap();
        let answers = [
            "xn--a",
            "a\\.example.com",
            "a b.example.com",
            "a/b.example.com",
        ]
        .map(|name| {
            matches!(
                guest
                    .resolve_addresses(again(&network), name.to_string())
                    .into_answer(),
                Ok(Err(ErrorCode::InvalidArgument))
            )
        });
        assert_eq!(
            answers, [true; 4],
            "resolve-addresses of xn--a, which no A-label spells, and of names beneath \
             *.example.com holding a backslash, a space, or a slash must each answer \
             invalid-argument before any query"
        );
    }

    /// Answers no name, counting each query dropped before it answered.
    #[derive(Default)]
    struct CountsCancelledLookups(Arc<std::sync::atomic::AtomicUsize>);

    /// Counts a query on its resolver as cancelled once dropped.
    struct CountsDrop(Arc<std::sync::atomic::AtomicUsize>);

    impl Drop for CountsDrop {
        fn drop(&mut self) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    impl kobako_runtime::net::Resolver for CountsCancelledLookups {
        fn resolve(&self, _name: &str) -> kobako_runtime::net::Resolving {
            let cancelled = CountsDrop(self.0.clone());
            Box::pin(std::future::poll_fn(move |_| {
                let _ = &cancelled;
                std::task::Poll::Pending
            }))
        }
    }

    // @behavior NW-085
    #[test]
    fn a_lookup_its_invocation_ends_before_it_answers_cancels_its_query() {
        let resolver = Arc::new(CountsCancelledLookups::default());
        let cancelled = resolver.0.clone();
        let mut guest = Invocation::hermetic(
            Some(vec![egress::Endpoint::new("slow.test", 443).unwrap()]),
            |config| config.resolver = resolver,
        );
        let network = guest.instance_network().unwrap();
        guest
            .resolve_addresses(again(&network), "slow.test".to_string())
            .into_answer()
            .unwrap()
            .expect("the endpoint names slow.test");
        let unanswered = cancelled.load(std::sync::atomic::Ordering::SeqCst);
        drop(guest);
        crate::waits::wait_until("the lookup's query being cancelled", || {
            cancelled.load(std::sync::atomic::Ordering::SeqCst) == 1
        });
        assert_eq!(
            unanswered, 0,
            "a lookup still unanswered must keep its query while its invocation runs, and the \
             invocation's end must cancel it"
        );
    }

    // @behavior NW-201
    #[test]
    fn a_lookup_of_an_address_answers_the_address_itself() {
        let mut guest = network_guest(egress::Endpoint::new("example.com", 443).unwrap());
        let network = guest.instance_network().unwrap();
        let mut answer_of = |name: &str| -> Vec<std::net::IpAddr> {
            let stream = guest
                .resolve_addresses(again(&network), name.to_string())
                .into_answer()
                .unwrap()
                .expect("an address needs no endpoint to be looked up");
            let mut answered = Vec::new();
            while let Some(address) = guest
                .resolve_next_address(again(&stream))
                .into_answer()
                .unwrap()
                .expect("an address answers at once, with no query")
            {
                answered.push(ip_addr(address));
            }
            answered
        };
        assert_eq!(
            [
                answer_of("10.1.2.3"),
                answer_of("127.1"),
                answer_of("0x7f.1"),
                answer_of("::1"),
                answer_of("::ffff:10.1.2.3"),
            ],
            [
                vec![std::net::IpAddr::from([10, 1, 2, 3])],
                vec![std::net::IpAddr::from([127, 0, 0, 1])],
                vec![std::net::IpAddr::from([127, 0, 0, 1])],
                vec![std::net::IpAddr::from([0, 0, 0, 0, 0, 0, 0, 1u16])],
                vec![std::net::IpAddr::from([10, 1, 2, 3])],
            ],
            "resolve-addresses of an IPv4 address in full and in a short form, and of a bare \
             IPv6 address, must each answer the address it spells, and an IPv4-mapped IPv6 \
             address its IPv4 address"
        );
    }

    // @behavior NW-031
    #[test]
    fn a_looked_up_name_connects_and_reads_back_its_virtual_address() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut guest = network_guest(
            egress::Endpoint::new("localhost", port)
                .unwrap()
                .with_protocol(egress::Protocol::Tcp)
                .with_addresses(vec![egress::Addresses::Local]),
        );
        let started = Instant::now();
        let (handed, connected) = run_task(Some(started + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let stream = guest
                .resolve_addresses(again(&network), "localhost".to_string())
                .into_answer()?
                .expect("an endpoint names the name");
            let answered = HostResolveAddressStream::subscribe(&mut guest, again(&stream))?;
            guest.block(answered)?;
            let mut handed = Vec::new();
            while let Some(IpAddress::Ipv4(address)) = guest
                .resolve_next_address(again(&stream))
                .into_answer()?
                .expect("localhost resolves")
            {
                handed.push(address);
            }
            // Each virtual address in turn, as a guest tries them, until one
            // reaches the IPv4 listener.
            for address in handed.clone() {
                let socket = guest
                    .create_tcp_socket(IpAddressFamily::Ipv4)
                    .into_answer()?
                    .expect("a network makes a socket");
                let remote = ipv4(address, port);
                if guest
                    .start_connect(again(&socket), again(&network), remote)
                    .into_answer()?
                    .is_err()
                {
                    continue;
                }
                let connecting = HostTcpSocket::subscribe(&mut guest, again(&socket))?;
                guest.block(again(&connecting))?;
                if guest.finish_connect(again(&socket)).into_answer()?.is_ok() {
                    let peer =
                        HostTcpSocket::remote_address(&mut guest, again(&socket)).into_answer()?;
                    return Ok((handed, Some((address, peer))));
                }
            }
            Ok::<_, wasmtime::Error>((handed, None))
        })
        .expect("the lookup and the connects answer");
        let Some((through, peer)) = connected else {
            panic!("no virtual address localhost answered reached the IPv4 listener: {handed:?}");
        };
        assert!(
            handed.first() == Some(&(198, 18, 0, 0))
                && matches!(
                    peer,
                    Ok(IpSocketAddress::Ipv4(Ipv4SocketAddress { address, .. })) if address == through
                ),
            "a lookup of a name an endpoint names must hand out its virtual addresses from the \
             bottom of the range, and a socket connected through one must read that virtual \
             address back as its peer"
        );
    }

    // @behavior NW-113
    #[test]
    fn a_socket_dropped_while_its_streams_live_traps() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let peer = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let (tcp_port, udp_port) = (
            listener.local_addr().unwrap().port(),
            peer.local_addr().unwrap().port(),
        );
        let mut guest = limited_network_guest(
            [
                egress::Endpoint::new("127.0.0.1", tcp_port)
                    .unwrap()
                    .with_protocol(egress::Protocol::Tcp),
                egress::Endpoint::new("127.0.0.1", udp_port)
                    .unwrap()
                    .with_protocol(egress::Protocol::Udp),
            ],
            None,
        );
        let at = |port| ipv4((127, 0, 0, 1), port);
        let answers = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let tcp = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            guest
                .start_connect(again(&tcp), again(&network), at(tcp_port))
                .into_answer()?
                .expect("an endpoint names the address");
            let connecting = HostTcpSocket::subscribe(&mut guest, again(&tcp))?;
            guest.block(again(&connecting))?;
            HostPollable::drop(&mut guest, owned(&connecting))?;
            let (input, output) = guest
                .finish_connect(again(&tcp))
                .into_answer()?
                .expect("the listener accepts");
            let streams_held = HostTcpSocket::drop(&mut guest, owned(&tcp)).is_err();
            HostInputStream::drop(&mut guest, owned(&input))?;
            HostOutputStream::drop(&mut guest, owned(&output))?;
            let ready = HostTcpSocket::subscribe(&mut guest, again(&tcp))?;
            let pollable_held = HostTcpSocket::drop(&mut guest, owned(&tcp)).is_err();
            HostPollable::drop(&mut guest, ready)?;
            let tcp_late = HostTcpSocket::drop(&mut guest, owned(&tcp)).is_ok();

            let udp = guest
                .create_udp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            let any = ipv4((0, 0, 0, 0), 0);
            HostUdpSocket::start_bind(&mut guest, again(&udp), again(&network), any)
                .into_answer()?
                .expect("an ephemeral bind is the implicit one");
            HostUdpSocket::finish_bind(&mut guest, again(&udp))
                .into_answer()?
                .expect("the bind settles");
            let (incoming, outgoing) = guest
                .stream(again(&udp), Some(at(udp_port)))
                .into_answer()?
                .expect("the udp endpoint names the peer");
            let again_early = guest
                .stream(again(&udp), Some(at(udp_port)))
                .into_answer()
                .is_err();
            let udp_early = HostUdpSocket::drop(&mut guest, owned(&udp)).is_err();
            HostIncomingDatagramStream::drop(&mut guest, owned(&incoming))?;
            HostOutgoingDatagramStream::drop(&mut guest, owned(&outgoing))?;
            let again_late = guest
                .stream(again(&udp), Some(at(udp_port)))
                .into_answer()?
                .map(|(incoming, outgoing)| {
                    HostIncomingDatagramStream::drop(&mut guest, owned(&incoming))?;
                    HostOutgoingDatagramStream::drop(&mut guest, owned(&outgoing))
                })
                .is_ok_and(|dropped| dropped.is_ok());
            let udp_late = HostUdpSocket::drop(&mut guest, owned(&udp)).is_ok();
            Ok::<_, wasmtime::Error>([
                streams_held,
                pollable_held,
                tcp_late,
                again_early,
                udp_early,
                again_late,
                udp_late,
            ])
        })
        .expect("the sockets connect");
        assert_eq!(
            answers, [true; 7],
            "a tcp-socket or udp-socket dropped while its streams or pollable live, and a second \
             udp stream while the first lives, must trap as wasmtime-wasi traps them, and each \
             must succeed once the children are dropped"
        );
    }

    // @behavior NW-194
    #[test]
    fn a_bind_to_port_zero_takes_a_free_virtual_port() {
        let mut guest = network_guest(egress::Endpoint::new("127.0.0.1", 9).unwrap());
        let answers = (|| {
            let network = guest.instance_network()?;
            // A TCP socket's local-address once bound to 0.0.0.0 port 0.
            let bound_tcp = |guest: &mut Invocation| {
                let tcp = guest
                    .create_tcp_socket(IpAddressFamily::Ipv4)
                    .into_answer()?
                    .expect("a network makes a socket");
                HostTcpSocket::start_bind(
                    guest,
                    again(&tcp),
                    again(&network),
                    ipv4((0, 0, 0, 0), 0),
                )
                .into_answer()?
                .expect("a bind to port 0 takes a free port");
                HostTcpSocket::finish_bind(guest, again(&tcp))
                    .into_answer()?
                    .expect("the bind settles");
                HostTcpSocket::local_address(guest, again(&tcp)).into_answer()
            };
            let tcp_end = bound_tcp(&mut guest)?;
            let udp = guest
                .create_udp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            HostUdpSocket::start_bind(
                &mut guest,
                again(&udp),
                again(&network),
                ipv4((0, 0, 0, 0), 0),
            )
            .into_answer()?
            .expect("a bind to port 0 takes a free port");
            HostUdpSocket::finish_bind(&mut guest, again(&udp))
                .into_answer()?
                .expect("the bind settles");
            let udp_end = HostUdpSocket::local_address(&mut guest, again(&udp)).into_answer()?;
            let other_end = bound_tcp(&mut guest)?;
            Ok::<_, wasmtime::Error>((
                tcp_end.map(socket_addr),
                udp_end.map(socket_addr),
                other_end.map(socket_addr),
            ))
        })()
        .unwrap();
        assert_eq!(
            answers,
            (
                Ok(socket_addr(ipv4((0, 0, 0, 0), 32768))),
                Ok(socket_addr(ipv4((0, 0, 0, 0), 32768))),
                Ok(socket_addr(ipv4((0, 0, 0, 0), 32769)))
            ),
            "a TCP and a UDP socket bound to 0.0.0.0 port 0 must each read 0.0.0.0 and the first \
             virtual port as their local-address, each protocol holding its own ports, and a \
             second TCP socket the next port, as inet_csk_get_port takes a free one"
        );
    }

    // @behavior NW-153
    #[test]
    fn a_udp_socket_answers_bound_and_empty_sends_as_wasmtimes() {
        let peer = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = peer.local_addr().unwrap().port();
        let mut guest = network_guest(
            egress::Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_protocol(egress::Protocol::Udp),
        );
        let answers = (|| {
            let network = guest.instance_network()?;
            let udp = guest
                .create_udp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            HostUdpSocket::start_bind(
                &mut guest,
                again(&udp),
                again(&network),
                ipv4((0, 0, 0, 0), 0),
            )
            .into_answer()?
            .expect("an ephemeral bind is the implicit one");
            let binding = HostUdpSocket::local_address(&mut guest, again(&udp))
                .into_answer()?
                .ok();
            HostUdpSocket::finish_bind(&mut guest, again(&udp))
                .into_answer()?
                .expect("the bind settles");
            let bound = HostUdpSocket::local_address(&mut guest, again(&udp))
                .into_answer()?
                .expect("a bound socket answers its address");
            let (_, outgoing) = guest
                .stream(again(&udp), Some(ipv4((127, 0, 0, 1), port)))
                .into_answer()?
                .expect("the udp endpoint names the peer");
            let permitted = guest
                .check_send(again(&outgoing))
                .into_answer()?
                .expect("a streaming socket permits");
            let empty = HostOutgoingDatagramStream::send(&mut guest, again(&outgoing), Vec::new())
                .into_answer()?
                .ok();
            let kept = HostOutgoingDatagramStream::send(
                &mut guest,
                again(&outgoing),
                vec![OutgoingDatagram {
                    data: b"x".to_vec(),
                    remote_address: None,
                }],
            )
            .into_answer()?
            .ok();
            let bound = socket_addr(bound);
            Ok::<_, wasmtime::Error>((
                binding.map(socket_addr),
                bound.port(),
                bound,
                permitted > 0,
                empty,
                kept,
            ))
        })()
        .expect("the socket streams");
        let (binding, ephemeral, bound, permitted, empty, kept) = answers;
        assert_eq!(
            (binding, ephemeral > 0, bound, permitted, empty, kept),
            (
                Some(socket_addr(ipv4((0, 0, 0, 0), ephemeral))),
                true,
                socket_addr(ipv4((0, 0, 0, 0), ephemeral)),
                true,
                Some(0),
                Some(1)
            ),
            "a UDP socket must answer local-address once its bind of 0.0.0.0:0 began, as the \
             address and ephemeral port its finished bind answers, and an empty send must answer \
             0 without spending check-send's permit, as wasmtime-wasi answers both"
        );
    }

    // @behavior NW-147
    #[test]
    fn a_producer_dropped_while_its_pollable_lives_traps() {
        let peer = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let udp_port = peer.local_addr().unwrap().port();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let http_port = server.local_addr().unwrap().port();
        let mut guest = limited_network_guest(
            [
                egress::Endpoint::new("127.0.0.1", udp_port)
                    .unwrap()
                    .with_protocol(egress::Protocol::Udp),
                egress::Endpoint::new("127.0.0.1", http_port).unwrap(),
                egress::Endpoint::new("localhost", 80)
                    .unwrap()
                    .with_addresses(vec![egress::Addresses::Local]),
            ],
            None,
        );
        let answers = (|| {
            let network = guest.instance_network()?;
            let udp = guest
                .create_udp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            let any = ipv4((0, 0, 0, 0), 0);
            HostUdpSocket::start_bind(&mut guest, again(&udp), again(&network), any)
                .into_answer()?
                .expect("an ephemeral bind is the implicit one");
            HostUdpSocket::finish_bind(&mut guest, again(&udp))
                .into_answer()?
                .expect("the bind settles");
            let peer_at = ipv4((127, 0, 0, 1), udp_port);
            let (incoming, outgoing) = guest
                .stream(again(&udp), Some(peer_at))
                .into_answer()?
                .expect("the udp endpoint names the peer");
            let readable = HostIncomingDatagramStream::subscribe(&mut guest, again(&incoming))?;
            let writable = HostOutgoingDatagramStream::subscribe(&mut guest, again(&outgoing))?;
            let datagrams_held = HostIncomingDatagramStream::drop(&mut guest, owned(&incoming))
                .is_err()
                && HostOutgoingDatagramStream::drop(&mut guest, owned(&outgoing)).is_err();
            HostPollable::drop(&mut guest, owned(&readable))?;
            HostPollable::drop(&mut guest, owned(&writable))?;
            let datagrams_late = HostIncomingDatagramStream::drop(&mut guest, owned(&incoming))
                .is_ok()
                && HostOutgoingDatagramStream::drop(&mut guest, owned(&outgoing)).is_ok();

            let lookup = guest
                .resolve_addresses(again(&network), "localhost".to_string())
                .into_answer()?
                .expect("an endpoint names localhost");
            let resolved = HostResolveAddressStream::subscribe(&mut guest, again(&lookup))?;
            let lookup_held = HostResolveAddressStream::drop(&mut guest, owned(&lookup)).is_err();
            HostPollable::drop(&mut guest, resolved)?;
            let lookup_late = HostResolveAddressStream::drop(&mut guest, owned(&lookup)).is_ok();

            let headers = HostFields::new(&mut guest)?;
            let request = HostOutgoingRequest::new(&mut guest, headers)?;
            guest
                .set_scheme(again(&request), Some(Scheme::Http))?
                .expect("http is a scheme");
            guest
                .set_authority(again(&request), Some(format!("127.0.0.1:{http_port}")))?
                .expect("an authority");
            let body = guest
                .body(again(&request))?
                .expect("a request hands out its body once");
            let future = guest
                .handle(owned(&request), None)
                .into_answer()?
                .expect("an http endpoint names the authority");
            HostOutgoingBody::drop(&mut guest, owned(&body))?;
            let arrived = HostFutureIncomingResponse::subscribe(&mut guest, again(&future))?;
            let future_held = HostFutureIncomingResponse::drop(&mut guest, owned(&future)).is_err();
            HostPollable::drop(&mut guest, owned(&arrived))?;
            let future_late = HostFutureIncomingResponse::drop(&mut guest, future).is_ok();
            Ok::<_, wasmtime::Error>([
                datagrams_held,
                datagrams_late,
                lookup_held,
                lookup_late,
                future_held,
                future_late,
            ])
        })()
        .expect("the producers are made");
        assert_eq!(
            answers, [true; 6],
            "a datagram stream, a resolve-address-stream, or a future-incoming-response dropped \
             while its pollable lives must trap, as wasmtime-wasi makes every pollable a child, \
             and each must drop once its pollable is gone"
        );
    }

    // @behavior NW-114
    #[test]
    fn a_tcp_socket_reads_its_own_end_only_once_connected() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let open = listener.local_addr().unwrap().port();
        let closed = 1;
        let tcp = |port| {
            egress::Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_protocol(egress::Protocol::Tcp)
        };
        let mut guest = limited_network_guest([tcp(open), tcp(closed)], None);
        let (during, failure, after) = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let connecting = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            guest
                .start_connect(
                    again(&connecting),
                    again(&network),
                    ipv4((127, 0, 0, 1), open),
                )
                .into_answer()?
                .expect("an endpoint names the listener");
            let during =
                HostTcpSocket::local_address(&mut guest, again(&connecting)).into_answer()?;
            let refused = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            guest
                .start_connect(
                    again(&refused),
                    again(&network),
                    ipv4((127, 0, 0, 1), closed),
                )
                .into_answer()?
                .expect("an endpoint names the closed port");
            let settled = HostTcpSocket::subscribe(&mut guest, again(&refused))?;
            guest.block(settled)?;
            let failure = guest.finish_connect(again(&refused)).into_answer()?.err();
            let after = (
                HostTcpSocket::local_address(&mut guest, again(&refused))
                    .into_answer()?
                    .map(socket_addr),
                HostTcpSocket::remote_address(&mut guest, again(&refused))
                    .into_answer()?
                    .err(),
            );
            Ok::<_, wasmtime::Error>((during.map(socket_addr), failure, after))
        })
        .expect("the connects answer");
        assert_eq!(
            (during, failure, after),
            (
                Err(ErrorCode::InvalidState),
                Some(ErrorCode::ConnectionRefused),
                (
                    Err(ErrorCode::ConnectionRefused),
                    Some(ErrorCode::ConnectionRefused)
                )
            ),
            "local-address of a TCP socket still connecting must answer invalid-state, and \
             local-address and remote-address of one whose connect was refused the connect's \
             error, as wasmtime-wasi answers each"
        );
    }

    // @behavior NW-283
    #[test]
    fn a_tcp_socket_never_listens() {
        let mut guest = network_guest(
            egress::Endpoint::new("127.0.0.1", 1)
                .unwrap()
                .with_protocol(egress::Protocol::Tcp),
        );
        let answers = (|| {
            let tcp = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            Ok::<_, wasmtime::Error>((
                guest
                    .set_listen_backlog_size(again(&tcp), 0)
                    .into_answer()?,
                guest
                    .set_listen_backlog_size(again(&tcp), 128)
                    .into_answer()?,
                guest.start_listen(again(&tcp)).into_answer()?,
                guest.finish_listen(again(&tcp)).into_answer()?,
                guest.accept(again(&tcp)).into_answer()?.err(),
                guest.is_listening(again(&tcp))?,
            ))
        })()
        .expect("each call answers");
        assert_eq!(
            answers,
            (
                Err(ErrorCode::InvalidArgument),
                Ok(()),
                Err(ErrorCode::AccessDenied),
                Err(ErrorCode::NotInProgress),
                Some(ErrorCode::InvalidState),
                false
            ),
            "a TCP socket must take a nonzero backlog, refuse a listen with access-denied, answer \
             finish-listen not-in-progress and accept invalid-state, and never read as listening"
        );
    }

    // @behavior NW-283
    #[test]
    fn a_tcp_socket_takes_a_backlog_until_it_connects() {
        let (mut guest, listener) = guest_and_listener();
        let port = listener.local_addr().unwrap().port();
        let answers = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let tcp = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            let any = ipv4((0, 0, 0, 0), 0);
            HostTcpSocket::start_bind(&mut guest, again(&tcp), again(&network), any)
                .into_answer()?
                .expect("an ephemeral bind is the implicit one");
            let binding = guest
                .set_listen_backlog_size(again(&tcp), 128)
                .into_answer()?;
            HostTcpSocket::finish_bind(&mut guest, again(&tcp))
                .into_answer()?
                .expect("the bind settles");
            let bound = guest
                .set_listen_backlog_size(again(&tcp), 128)
                .into_answer()?;
            let (connected, _, _) = connect_loopback(&mut guest, &network, port)?;
            let connected = guest
                .set_listen_backlog_size(again(&connected), 128)
                .into_answer()?;
            Ok::<_, wasmtime::Error>([binding, bound, connected])
        });
        assert_eq!(
            answers.ok(),
            Some([Ok(()), Ok(()), Err(ErrorCode::InvalidState)]),
            "set-listen-backlog-size must take a backlog on a socket binding or bound, and answer \
             invalid-state on one connected, the states tcp.wit names"
        );
    }

    // @behavior NW-284
    #[test]
    fn a_udp_socket_answers_the_peer_it_streams_to_as_its_remote_end() {
        let peer = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = peer.local_addr().unwrap().port();
        let mut guest = network_guest(
            egress::Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_protocol(egress::Protocol::Udp),
        );
        let answers = (|| {
            let network = guest.instance_network()?;
            let udp = guest
                .create_udp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            let unbound = HostUdpSocket::remote_address(&mut guest, again(&udp))
                .into_answer()?
                .err();
            HostUdpSocket::start_bind(
                &mut guest,
                again(&udp),
                again(&network),
                ipv4((0, 0, 0, 0), 0),
            )
            .into_answer()?
            .expect("an ephemeral bind is the implicit one");
            HostUdpSocket::finish_bind(&mut guest, again(&udp))
                .into_answer()?
                .expect("the bind settles");
            let bound = HostUdpSocket::remote_address(&mut guest, again(&udp))
                .into_answer()?
                .err();
            guest
                .stream(again(&udp), Some(ipv4((127, 0, 0, 1), port)))
                .into_answer()?
                .expect("the udp endpoint names the peer");
            let streaming = HostUdpSocket::remote_address(&mut guest, again(&udp))
                .into_answer()?
                .ok()
                .map(socket_addr);
            Ok::<_, wasmtime::Error>((unbound, bound, streaming))
        })()
        .expect("each call answers");
        assert_eq!(
            answers,
            (
                Some(ErrorCode::InvalidState),
                Some(ErrorCode::InvalidState),
                Some(socket_addr(ipv4((127, 0, 0, 1), port)))
            ),
            "remote-address of a UDP socket must answer invalid-state unbound and bound, and the \
             peer its streams reach once streaming, as wasmtime-wasi answers a socket with and \
             without a peer"
        );
    }

    // @behavior NW-167
    #[test]
    fn a_tcp_socket_whose_connect_failed_connects_no_more() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut guest = network_guest(egress::Endpoint::new("127.0.0.1", port).unwrap());
        let answers = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let socket = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            let started = guest
                .start_connect(
                    again(&socket),
                    again(&network),
                    ipv4((127, 0, 0, 1), port ^ 1),
                )
                .into_answer()?;
            let refused = guest
                .finish_connect(again(&socket))
                .into_answer()?
                .map(drop);
            let later = guest
                .start_connect(again(&socket), again(&network), ipv4((127, 0, 0, 1), port))
                .into_answer()?;
            Ok::<_, wasmtime::Error>((started, refused, later))
        })
        .expect("the calls answer");
        assert_eq!(
            answers,
            (
                Ok(()),
                Err(ErrorCode::AccessDenied),
                Err(ErrorCode::InvalidState)
            ),
            "a TCP socket's start-connect no endpoint allows must succeed and its finish-connect \
             answer access-denied, as wasmtime-wasi's connect fails once under way, and a later \
             connect it would allow invalid-state, as sockets.wit closes a socket after a failed \
             connection attempt"
        );
    }

    // @behavior NW-166
    #[test]
    fn a_udp_stream_leaves_a_bind_under_way_standing() {
        let peer = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = peer.local_addr().unwrap().port();
        let mut guest = network_guest(
            egress::Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_protocol(egress::Protocol::Udp),
        );
        let answers = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let socket = guest
                .create_udp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            HostUdpSocket::start_bind(
                &mut guest,
                again(&socket),
                again(&network),
                ipv4((0, 0, 0, 0), 0),
            )
            .into_answer()?
            .expect("an ephemeral bind is the implicit one");
            guest
                .stream(again(&socket), Some(ipv4((127, 0, 0, 1), port)))
                .into_answer()?
                .expect("a socket whose bind began streams");
            let rebind = HostUdpSocket::start_bind(
                &mut guest,
                again(&socket),
                again(&network),
                ipv4((0, 0, 0, 0), 0),
            )
            .into_answer()?;
            let finished = HostUdpSocket::finish_bind(&mut guest, again(&socket)).into_answer()?;
            Ok::<_, wasmtime::Error>((rebind, finished))
        })
        .expect("the calls answer");
        assert_eq!(
            answers,
            (Err(ErrorCode::ConcurrencyConflict), Ok(())),
            "a UDP socket streaming between start-bind and finish-bind must answer another \
             start-bind concurrency-conflict and let finish-bind settle, as wasmtime keeps its \
             bind under way apart from its streams"
        );
    }

    // @behavior NW-115
    #[test]
    fn one_datagram_receive_answers_at_most_sixteen() {
        let peer = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = peer.local_addr().unwrap().port();
        let mut guest = network_guest(
            egress::Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_protocol(egress::Protocol::Udp),
        );
        let batches = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let socket = guest
                .create_udp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            HostUdpSocket::start_bind(
                &mut guest,
                again(&socket),
                again(&network),
                ipv4((0, 0, 0, 0), 0),
            )
            .into_answer()?
            .expect("an ephemeral bind is the implicit one");
            HostUdpSocket::finish_bind(&mut guest, again(&socket))
                .into_answer()?
                .expect("the bind settles");
            let (incoming, outgoing) = guest
                .stream(again(&socket), Some(ipv4((127, 0, 0, 1), port)))
                .into_answer()?
                .expect("the udp endpoint names the peer");
            let room = HostOutgoingDatagramStream::subscribe(&mut guest, again(&outgoing))?;
            guest.block(again(&room))?;
            guest
                .check_send(again(&outgoing))
                .into_answer()?
                .expect("the stream with room permits a datagram");
            HostOutgoingDatagramStream::send(
                &mut guest,
                again(&outgoing),
                vec![OutgoingDatagram {
                    data: b"hi".to_vec(),
                    remote_address: None,
                }],
            )
            .into_answer()?
            .expect("the datagram is sent");
            let mut buf = [0; 16];
            let (_, guest_end) = peer.recv_from(&mut buf)?;
            for _ in 0..20 {
                peer.send_to(b"ping", guest_end)?;
            }
            let socket = guest.table_mut().get(&incoming)?.socket.clone();
            crate::waits::wait_until("the twenty datagrams queued", || {
                socket.sock.receive_queue_len() == 20
            });
            let mut batches = Vec::new();
            while batches.iter().sum::<usize>() < 20 {
                let arrived = HostIncomingDatagramStream::subscribe(&mut guest, again(&incoming))?;
                guest.block(again(&arrived))?;
                HostPollable::drop(&mut guest, owned(&arrived))?;
                batches.push(
                    guest
                        .receive(again(&incoming), 100)
                        .into_answer()?
                        .expect("the peer's datagrams are received")
                        .len(),
                );
            }
            Ok::<_, wasmtime::Error>(batches)
        })
        .expect("the datagrams arrive");
        assert_eq!(
            batches,
            [16, 4],
            "receive with max-results 100 of twenty queued datagrams must answer sixteen, then the \
             other four, as wasmtime-wasi bounds one receive"
        );
    }

    // @behavior NW-221
    #[test]
    fn a_datagram_stream_hands_out_only_its_own_peers_datagrams() {
        let first = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let second = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let ports = [&first, &second].map(|peer| peer.local_addr().unwrap().port());
        let mut guest = limited_network_guest(
            ports.map(|port| {
                egress::Endpoint::new("127.0.0.1", port)
                    .unwrap()
                    .with_protocol(egress::Protocol::Udp)
            }),
            None,
        );
        let received = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let socket = guest
                .create_udp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            HostUdpSocket::start_bind(
                &mut guest,
                again(&socket),
                again(&network),
                ipv4((0, 0, 0, 0), 0),
            )
            .into_answer()?
            .expect("an ephemeral bind is the implicit one");
            HostUdpSocket::finish_bind(&mut guest, again(&socket))
                .into_answer()?
                .expect("the bind settles");
            let mut received = Vec::new();
            for (peer, port) in [&first, &second].into_iter().zip(ports) {
                let (incoming, outgoing) = guest
                    .stream(again(&socket), Some(ipv4((127, 0, 0, 1), port)))
                    .into_answer()?
                    .expect("the udp endpoint names the peer");
                let room = HostOutgoingDatagramStream::subscribe(&mut guest, again(&outgoing))?;
                guest.block(again(&room))?;
                HostPollable::drop(&mut guest, owned(&room))?;
                guest
                    .check_send(again(&outgoing))
                    .into_answer()?
                    .expect("the stream with room permits a datagram");
                HostOutgoingDatagramStream::send(
                    &mut guest,
                    again(&outgoing),
                    vec![OutgoingDatagram {
                        data: b"hi".to_vec(),
                        remote_address: None,
                    }],
                )
                .into_answer()?
                .expect("the datagram is sent");
                let mut buf = [0; 16];
                let (_, guest_end) = peer.recv_from(&mut buf)?;
                peer.send_to(&port.to_be_bytes(), guest_end)?;
                // The first peer's datagram is left unread as the socket
                // moves on; the second stream reads until its own arrives.
                let arrived = HostIncomingDatagramStream::subscribe(&mut guest, again(&incoming))?;
                guest.block(again(&arrived))?;
                HostPollable::drop(&mut guest, owned(&arrived))?;
                while port == ports[1] && received.is_empty() {
                    let arrived =
                        HostIncomingDatagramStream::subscribe(&mut guest, again(&incoming))?;
                    guest.block(again(&arrived))?;
                    HostPollable::drop(&mut guest, owned(&arrived))?;
                    received = guest
                        .receive(again(&incoming), 100)
                        .into_answer()?
                        .expect("the stream's peer is read");
                }
                HostIncomingDatagramStream::drop(&mut guest, owned(&incoming))?;
                HostOutgoingDatagramStream::drop(&mut guest, owned(&outgoing))?;
            }
            Ok::<_, wasmtime::Error>(received)
        })
        .expect("the second peer's datagram arrives");
        assert_eq!(
            received
                .iter()
                .map(|datagram| (
                    datagram.data.clone(),
                    format!("{:?}", datagram.remote_address)
                ))
                .collect::<Vec<_>>(),
            [(
                ports[1].to_be_bytes().to_vec(),
                format!("{:?}", ipv4((127, 0, 0, 1), ports[1]))
            )],
            "a datagram stream made with a second peer must hand out that peer's datagram alone, \
             dropping the one the first peer sent before, as wasmtime-wasi limits a stream to \
             the peer it was made with"
        );
    }

    // @behavior NW-055
    #[test]
    fn a_udp_socket_streams_only_with_a_peer_it_names() {
        let peer = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        peer.set_read_timeout(Some(MAX_WAIT)).unwrap();
        let port = peer.local_addr().unwrap().port();
        let mut guest = network_guest(
            egress::Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_protocol(egress::Protocol::Udp),
        );
        let at = |port| ipv4((127, 0, 0, 1), port);
        let any = |port| ipv4((0, 0, 0, 0), port);
        let started = Instant::now();
        let (fixed, peerless, answer) = run_task(Some(started + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let fixed_socket = guest
                .create_udp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            let fixed = HostUdpSocket::start_bind(
                &mut guest,
                again(&fixed_socket),
                again(&network),
                any(4000),
            )
            .into_answer()?;
            let socket = guest
                .create_udp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            HostUdpSocket::start_bind(&mut guest, again(&socket), again(&network), any(0))
                .into_answer()?
                .expect("an ephemeral bind is the implicit one");
            HostUdpSocket::finish_bind(&mut guest, again(&socket))
                .into_answer()?
                .expect("the bind settles");
            let peerless = guest.stream(again(&socket), None).into_answer()?.map(drop);
            let (incoming, outgoing) = guest
                .stream(again(&socket), Some(at(port)))
                .into_answer()?
                .expect("the udp endpoint names the peer");
            let room = HostOutgoingDatagramStream::subscribe(&mut guest, again(&outgoing))?;
            guest.block(again(&room))?;
            guest
                .check_send(again(&outgoing))
                .into_answer()?
                .expect("the stream with room permits a datagram");
            let sent = HostOutgoingDatagramStream::send(
                &mut guest,
                again(&outgoing),
                vec![OutgoingDatagram {
                    data: b"ping".to_vec(),
                    remote_address: None,
                }],
            );
            if !matches!(sent, Ok(1)) {
                return Err(wasmtime::Error::msg("the datagram was not sent"));
            }
            let mut buf = [0; 16];
            let (n, from) = peer.recv_from(&mut buf)?;
            peer.send_to(&buf[..n].to_ascii_uppercase(), from)?;
            let arrived = HostIncomingDatagramStream::subscribe(&mut guest, again(&incoming))?;
            guest.block(again(&arrived))?;
            let answer = guest
                .receive(again(&incoming), 4)
                .into_answer()?
                .expect("the peer's datagram is received");
            Ok((fixed, peerless, answer))
        })
        .expect("the bind, the stream, and the round trip answer");
        assert!(
            matches!(fixed, Err(ErrorCode::AccessDenied))
                && matches!(peerless, Err(ErrorCode::AccessDenied))
                && answer.len() == 1
                && answer[0].data == b"PING"
                && matches!(
                    answer[0].remote_address,
                    IpSocketAddress::Ipv4(Ipv4SocketAddress {
                        address: (127, 0, 0, 1),
                        port: p,
                    }) if p == port
                ),
            "a UDP socket must refuse a fixed-port bind and a stream with no peer as \
             access-denied, and carry a datagram both ways with the peer a udp endpoint names; \
             got bind {fixed:?}, peerless {peerless:?}, received {} datagram(s)",
            answer.len()
        );
    }

    fn ipv4(address: (u8, u8, u8, u8), port: u16) -> IpSocketAddress {
        IpSocketAddress::Ipv4(Ipv4SocketAddress { port, address })
    }

    /// `address` as std names it, so that two compare.
    fn socket_addr(address: IpSocketAddress) -> std::net::SocketAddr {
        match address {
            IpSocketAddress::Ipv4(Ipv4SocketAddress {
                port,
                address: (a, b, c, d),
            }) => (std::net::Ipv4Addr::new(a, b, c, d), port).into(),
            IpSocketAddress::Ipv6(v6) => {
                let (a, b, c, d, e, f, g, h) = v6.address;
                std::net::SocketAddrV6::new(
                    std::net::Ipv6Addr::new(a, b, c, d, e, f, g, h),
                    v6.port,
                    v6.flow_info,
                    v6.scope_id,
                )
                .into()
            }
        }
    }

    /// `address` as std names it, so that two compare.
    fn ip_addr(address: IpAddress) -> std::net::IpAddr {
        match address {
            IpAddress::Ipv4((a, b, c, d)) => std::net::Ipv4Addr::new(a, b, c, d).into(),
            IpAddress::Ipv6((a, b, c, d, e, f, g, h)) => {
                std::net::Ipv6Addr::new(a, b, c, d, e, f, g, h).into()
            }
        }
    }

    /// A guest whose network reaches a loopback listener over TCP and UDP,
    /// and the listener's port.
    fn guest_and_listener() -> (Invocation, std::net::TcpListener) {
        let (listener, endpoint) = loopback_listener();
        (network_guest(endpoint), listener)
    }

    /// A guest as `guest_and_listener` makes one, allotted `memory_limit`
    /// bytes.
    fn guest_and_listener_within(memory_limit: usize) -> (Invocation, std::net::TcpListener) {
        let (listener, endpoint) = loopback_listener();
        let guest = Invocation::hermetic(Some(vec![endpoint]), |config| {
            config.limits.memory_limit = Some(memory_limit)
        });
        (guest, listener)
    }

    /// Dials the host as its own network does, keeping each stream, so a test
    /// fills the host's send buffer once the guest is connected.
    #[derive(Default)]
    struct FillsHostSendBuffer {
        dialed: std::sync::Mutex<Vec<std::net::TcpStream>>,
    }

    impl kobako_runtime::net::Stack for FillsHostSendBuffer {
        fn connect(&self, addr: std::net::SocketAddr) -> std::io::Result<std::net::TcpStream> {
            let stream = kobako_runtime::net::HostInet.connect(addr)?;
            self.dialed.lock().unwrap().push(stream.try_clone()?);
            Ok(stream)
        }

        fn interface_addrs(&self) -> std::io::Result<Vec<std::net::IpAddr>> {
            kobako_runtime::net::HostInet.interface_addrs()
        }
    }

    impl FillsHostSendBuffer {
        /// Write to each stream dialed until the host takes no more, its peer
        /// reading nothing, so nothing the guest queues leaves.
        fn fill(&self) {
            use std::io::Write as _;
            for mut stream in self.dialed.lock().unwrap().iter() {
                loop {
                    match stream.write(&[0; 64 * 1024]) {
                        Ok(_) => {}
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => break,
                        Err(err) => panic!(
                            "a connected stream must take bytes until the host holds no more, \
                             failed with {err}; the guest's connect must finish before the fill"
                        ),
                    }
                }
            }
        }
    }

    /// A hermetic guest dialing the loopback listener through a
    /// `FillsHostSendBuffer`, and that listener and stack.
    fn guest_filling_host_send_buffer()
    -> (Invocation, std::net::TcpListener, Arc<FillsHostSendBuffer>) {
        let (listener, endpoint) = loopback_listener();
        let stack = Arc::new(FillsHostSendBuffer::default());
        let guest = Invocation::hermetic(Some(vec![endpoint]), |config| {
            config.stack = stack.clone();
        });
        (guest, listener, stack)
    }

    /// Write to `output` until it permits no more, the host taking nothing.
    fn fill_output(
        guest: &mut Invocation,
        output: &Resource<OutputStream>,
    ) -> wasmtime::Result<()> {
        loop {
            match guest.check_write(again(output)).into_answer()? {
                Ok(0) => return Ok(()),
                Ok(room) => {
                    HostOutputStream::write(
                        guest,
                        again(output),
                        vec![b'x'; room.min(4096) as usize],
                    )
                    .into_answer()?
                    .expect("the stream takes what it permitted");
                }
                Err(err) => {
                    return Err(wasmtime::Error::msg(format!(
                        "the stream failed while filling: {err:?}"
                    )));
                }
            }
        }
    }

    /// A loopback listener, and the endpoint that reaches it.
    fn loopback_listener() -> (std::net::TcpListener, egress::Endpoint) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let endpoint = egress::Endpoint::new("127.0.0.1", port)
            .unwrap()
            .with_protocol(egress::Protocol::Tcp)
            .with_addresses(vec![egress::Addresses::Local]);
        (listener, endpoint)
    }

    /// A TCP socket of `guest`'s connected to the loopback listener at
    /// `port`, and its streams.
    fn connect_loopback(
        guest: &mut Invocation,
        network: &Resource<Network>,
        port: u16,
    ) -> wasmtime::Result<(
        Resource<TcpSocket>,
        Resource<InputStream>,
        Resource<OutputStream>,
    )> {
        let socket = guest
            .create_tcp_socket(IpAddressFamily::Ipv4)
            .into_answer()?
            .expect("a network makes a socket");
        guest
            .start_connect(again(&socket), again(network), ipv4((127, 0, 0, 1), port))
            .into_answer()?
            .expect("the endpoint names the listener");
        let connecting = HostTcpSocket::subscribe(guest, again(&socket))?;
        guest.block(again(&connecting))?;
        let (input, output) = guest
            .finish_connect(again(&socket))
            .into_answer()?
            .expect("the listener accepts");
        Ok((socket, input, output))
    }

    // @behavior NW-202
    #[test]
    fn a_tcp_sockets_send_buffer_grows_once_it_connects() {
        let (mut guest, listener) = guest_and_listener();
        let port = listener.local_addr().unwrap().port();
        let sizes = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let mut sizes = Vec::new();
            for set in [None, Some(1000)] {
                let socket = guest
                    .create_tcp_socket(IpAddressFamily::Ipv4)
                    .into_answer()?
                    .expect("a network makes a socket");
                if let Some(size) = set {
                    HostTcpSocket::set_send_buffer_size(&mut guest, again(&socket), size)
                        .into_answer()?
                        .expect("a send buffer size is set");
                }
                let read = |guest: &mut Invocation| -> wasmtime::Result<(u64, u64)> {
                    Ok((
                        HostTcpSocket::send_buffer_size(guest, again(&socket))
                            .into_answer()?
                            .expect("the size reads"),
                        HostTcpSocket::receive_buffer_size(guest, again(&socket))
                            .into_answer()?
                            .expect("the size reads"),
                    ))
                };
                let before = read(&mut guest)?;
                guest
                    .start_connect(again(&socket), again(&network), ipv4((127, 0, 0, 1), port))
                    .into_answer()?
                    .expect("the endpoint names the listener");
                let connecting = HostTcpSocket::subscribe(&mut guest, again(&socket))?;
                guest.block(again(&connecting))?;
                guest
                    .finish_connect(again(&socket))
                    .into_answer()?
                    .expect("the listener accepts");
                sizes.push((before, read(&mut guest)?));
            }
            Ok::<_, wasmtime::Error>(sizes)
        })
        .unwrap();
        assert_eq!(
            sizes,
            [
                ((8_192, 32_768), (32_768, 32_768)),
                ((2_304, 32_768), (2_304, 32_768)),
            ],
            "send-buffer-size of a new TCP socket must read Linux's tcp_wmem default of 16384, \
             halved as wasmtime-wasi halves what Linux doubles, until it connects, then the \
             socket's own 65536 halved; one set to 1000 must read Linux's least of 4608 halved \
             before and after; receive-buffer-size reads 65536 halved throughout"
        );
    }

    // @behavior NW-165
    #[test]
    fn a_read_of_nothing_after_a_failed_read_answers_closed() {
        let (mut guest, listener) = guest_and_listener();
        let port = listener.local_addr().unwrap().port();
        let answers = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let (_, input, output) = connect_loopback(&mut guest, &network, port)?;
            let (peer, _) = listener.accept().unwrap();
            // The peer closes with these bytes unread, so it resets.
            guest
                .blocking_write_and_flush(again(&output), b"unread".to_vec())
                .into_answer()?
                .expect("the bytes leave");
            peer.set_read_timeout(Some(MAX_WAIT))?;
            let arrived = peer.peek(&mut [0; 1]);
            assert!(
                arrived.as_ref().is_ok_and(|n| *n > 0),
                "the bytes the guest wrote never reached its peer, got {arrived:?}"
            );
            drop(peer);
            let failed = loop {
                let readable = HostInputStream::subscribe(&mut guest, again(&input))?;
                guest.block(again(&readable))?;
                HostPollable::drop(&mut guest, owned(&readable))?;
                match guest.read(again(&input), 8).into_answer()? {
                    Ok(bytes) if bytes.is_empty() => continue,
                    answer => break answer.is_err(),
                }
            };
            let nothing = matches!(
                guest.read(again(&input), 0).into_answer()?,
                Err(crate::preview2::error::StreamError::Closed)
            );
            Ok::<_, wasmtime::Error>((failed, nothing))
        })
        .expect("the calls answer");
        assert_eq!(
            answers,
            (true, true),
            "input-stream.read of nothing after a read failed on a reset must answer closed, as \
             wasmtime's stream closes on a failed read"
        );
    }

    // @behavior NW-155
    #[test]
    fn a_flushing_streams_pollable_waits_until_what_it_flushes_has_left() {
        for _ in 0..MAX_HOLD_ATTEMPTS {
            let (while_held, room_then, after) = flush_beside_a_full_host();
            // The host was still moving what the fill wrote on to the peer,
            // and then took the flush: the stream offers room, so nothing was
            // held, and another attempt is needed.
            if while_held.contains(&0) && room_then.is_some_and(|room| room > 0) {
                continue;
            }
            assert!(
                while_held == [1] && after.is_some_and(|room| room > 0),
                "output-stream.subscribe after a flush the peer has not taken must not be ready, \
                 only the zero-length clock beside it, and once the peer reads, it must be ready \
                 with check-write offering bytes; polled {while_held:?} offering {room_then:?}, \
                 then offered {after:?}"
            );
            return;
        }
        panic!(
            "the host took each of {MAX_HOLD_ATTEMPTS} flushes at once, so none was held; \
             FillsHostSendBuffer::fill must leave the host's send buffer full"
        );
    }

    /// How many times a flush is tried beside a host that may still drain.
    const MAX_HOLD_ATTEMPTS: usize = 10;

    /// Flush a stream whose bytes the host cannot take, its peer reading
    /// nothing, answering what a poll beside a zero-length clock found ready,
    /// what check-write offered then, and what it offered once the peer read.
    fn flush_beside_a_full_host() -> (Vec<u32>, Option<u64>, Option<u64>) {
        let (mut guest, listener, stack) = guest_filling_host_send_buffer();
        let port = listener.local_addr().unwrap().port();
        let answers = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let socket = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            HostTcpSocket::set_send_buffer_size(&mut guest, again(&socket), 4096)
                .into_answer()?
                .expect("a socket takes a send buffer");
            guest
                .start_connect(again(&socket), again(&network), ipv4((127, 0, 0, 1), port))
                .into_answer()?
                .expect("the endpoint names the listener");
            let connecting = HostTcpSocket::subscribe(&mut guest, again(&socket))?;
            guest.block(again(&connecting))?;
            let (_, output) = guest
                .finish_connect(again(&socket))
                .into_answer()?
                .expect("the listener accepts");
            let (mut peer, _) = listener.accept().unwrap();
            // The host takes nothing more and the peer reads nothing, so
            // what a flush holds cannot leave.
            stack.fill();
            fill_output(&mut guest, &output)?;
            guest
                .flush(again(&output))
                .into_answer()?
                .expect("a connected stream flushes");
            let writable = HostOutputStream::subscribe(&mut guest, again(&output))?;
            let now = guest.subscribe_duration(0)?;
            let while_held = guest.poll(vec![again(&writable), again(&now)])?;
            let room_then = guest.check_write(again(&output)).into_answer()?.ok();
            if while_held.contains(&0) {
                return Ok::<_, wasmtime::Error>((while_held, room_then, None, None));
            }
            let reader = std::thread::spawn(move || {
                let mut sink = [0u8; 65536];
                while std::io::Read::read(&mut peer, &mut sink).is_ok_and(|n| n > 0) {}
            });
            guest.block(again(&writable))?;
            let after = guest.check_write(again(&output)).into_answer()?.ok();
            Ok((while_held, room_then, after, Some(reader)))
        })
        .expect("the stream fills and drains");
        let (while_held, room_then, after, _reader) = answers;
        (while_held, room_then, after)
    }

    // @behavior NW-089
    #[test]
    fn an_address_wasi_calls_invalid_answers_invalid_argument() {
        let (mut guest, _listener) = guest_and_listener();
        let network = guest.instance_network().unwrap();
        let connect = |guest: &mut Invocation, to| {
            let socket = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()
                .unwrap()
                .expect("a network makes a socket");
            guest
                .start_connect(again(&socket), again(&network), to)
                .into_answer()
                .unwrap()
        };
        let connects = [
            connect(&mut guest, ipv4((0, 0, 0, 0), 80)),
            connect(&mut guest, ipv4((127, 0, 0, 1), 0)),
            connect(&mut guest, ipv4((255, 255, 255, 255), 80)),
            connect(&mut guest, ipv4((224, 0, 0, 1), 80)),
        ];
        let udp = guest
            .create_udp_socket(IpAddressFamily::Ipv4)
            .into_answer()
            .unwrap()
            .expect("a network makes a socket");
        let tcp_bind = {
            let socket = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()
                .unwrap()
                .expect("a network makes a socket");
            HostTcpSocket::start_bind(
                &mut guest,
                again(&socket),
                again(&network),
                ipv4((224, 0, 0, 1), 0),
            )
            .into_answer()
            .unwrap()
        };
        let udp_bind = HostUdpSocket::start_bind(
            &mut guest,
            again(&udp),
            again(&network),
            ipv4((224, 0, 0, 1), 0),
        )
        .into_answer()
        .unwrap();
        let bound = guest
            .create_udp_socket(IpAddressFamily::Ipv4)
            .into_answer()
            .unwrap()
            .expect("a network makes a socket");
        HostUdpSocket::start_bind(
            &mut guest,
            again(&bound),
            again(&network),
            ipv4((0, 0, 0, 0), 0),
        )
        .into_answer()
        .unwrap()
        .expect("an ephemeral bind is the implicit one");
        HostUdpSocket::finish_bind(&mut guest, again(&bound))
            .into_answer()
            .unwrap()
            .expect("the bind settles");
        let mut stream = |to| {
            guest
                .stream(again(&bound), Some(to))
                .into_answer()
                .unwrap()
                .map(drop)
        };
        let streams = [
            stream(ipv4((0, 0, 0, 0), 80)),
            stream(ipv4((127, 0, 0, 1), 0)),
            stream(ipv4((255, 255, 255, 255), 80)),
            stream(ipv4((224, 0, 0, 1), 80)),
        ];
        assert_eq!(
            (connects, tcp_bind, udp_bind, streams),
            (
                [Err(ErrorCode::InvalidArgument); 4],
                Err(ErrorCode::InvalidArgument),
                Err(ErrorCode::AccessDenied),
                [
                    Err(ErrorCode::InvalidArgument),
                    Err(ErrorCode::InvalidArgument),
                    Err(ErrorCode::AccessDenied),
                    Err(ErrorCode::AccessDenied)
                ]
            ),
            "start-connect to 0.0.0.0, port 0, a broadcast, or a multicast address, and a TCP \
             start-bind to a multicast address, must answer invalid-argument; a UDP socket \
             checks only the unspecified address and port 0 that way, as wasmtime's, so its \
             multicast bind and broadcast or multicast stream answer access-denied"
        );
    }

    // @behavior NW-200
    #[test]
    fn an_address_of_another_family_answers_invalid_argument() {
        let (mut guest, _listener) = guest_and_listener();
        let network = guest.instance_network().unwrap();
        let loopback = || {
            IpSocketAddress::Ipv6(Ipv6SocketAddress {
                port: 80,
                flow_info: 0,
                address: (0, 0, 0, 0, 0, 0, 0, 1),
                scope_id: 0,
            })
        };
        let mut tcp = || {
            guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()
                .unwrap()
                .expect("a network makes a socket")
        };
        let (bound, connected) = (tcp(), tcp());
        let tcp_bind =
            HostTcpSocket::start_bind(&mut guest, again(&bound), again(&network), loopback())
                .into_answer()
                .unwrap();
        let tcp_connect = guest
            .start_connect(again(&connected), again(&network), loopback())
            .into_answer()
            .unwrap();
        let mut udp = || {
            guest
                .create_udp_socket(IpAddressFamily::Ipv4)
                .into_answer()
                .unwrap()
                .expect("a network makes a socket")
        };
        let (unbound, streaming) = (udp(), udp());
        let udp_bind =
            HostUdpSocket::start_bind(&mut guest, again(&unbound), again(&network), loopback())
                .into_answer()
                .unwrap();
        HostUdpSocket::start_bind(
            &mut guest,
            again(&streaming),
            again(&network),
            ipv4((0, 0, 0, 0), 0),
        )
        .into_answer()
        .unwrap()
        .expect("an ephemeral bind is the implicit one");
        HostUdpSocket::finish_bind(&mut guest, again(&streaming))
            .into_answer()
            .unwrap()
            .expect("the bind settles");
        let udp_stream = guest
            .stream(again(&streaming), Some(loopback()))
            .into_answer()
            .unwrap()
            .map(drop);
        assert_eq!(
            [tcp_bind, tcp_connect, udp_bind, udp_stream],
            [Err(ErrorCode::InvalidArgument); 4],
            "an IPv4 socket's start-bind, start-connect, or stream to an IPv6 address must answer \
             invalid-argument, as WIT names an address of the wrong family"
        );
    }

    // @behavior NW-090
    #[test]
    fn a_second_start_while_one_is_under_way_answers_concurrency_conflict() {
        let (mut guest, listener) = guest_and_listener();
        let port = listener.local_addr().unwrap().port();
        let network = guest.instance_network().unwrap();
        let socket = guest
            .create_tcp_socket(IpAddressFamily::Ipv4)
            .into_answer()
            .unwrap()
            .expect("a network makes a socket");
        let to = ipv4((127, 0, 0, 1), port);
        let first = guest
            .start_connect(again(&socket), again(&network), to)
            .into_answer();
        let second = guest
            .start_connect(again(&socket), again(&network), to)
            .into_answer();
        let bound_while_connecting = HostTcpSocket::start_bind(
            &mut guest,
            again(&socket),
            again(&network),
            ipv4((0, 0, 0, 0), 0),
        )
        .into_answer();
        let udp = guest
            .create_udp_socket(IpAddressFamily::Ipv4)
            .into_answer()
            .unwrap()
            .expect("a network makes a socket");
        let bound = HostUdpSocket::start_bind(
            &mut guest,
            again(&udp),
            again(&network),
            ipv4((0, 0, 0, 0), 0),
        )
        .into_answer();
        let rebound = HostUdpSocket::start_bind(
            &mut guest,
            again(&udp),
            again(&network),
            ipv4((0, 0, 0, 0), 0),
        )
        .into_answer();
        assert_eq!(
            (
                first.unwrap(),
                second.unwrap(),
                bound_while_connecting.unwrap(),
                bound.unwrap(),
                rebound.unwrap()
            ),
            (
                Ok(()),
                Err(ErrorCode::ConcurrencyConflict),
                Err(ErrorCode::ConcurrencyConflict),
                Ok(()),
                Err(ErrorCode::ConcurrencyConflict)
            ),
            "start-connect again, or a TCP start-bind, while a connect is under way, and \
             start-bind again before its finish, must answer concurrency-conflict"
        );
    }

    // @behavior NW-091
    #[test]
    fn a_tcp_sockets_pollable_waits_only_on_its_connect() {
        let (mut guest, listener, stack) = guest_filling_host_send_buffer();
        let port = listener.local_addr().unwrap().port();
        let answered = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let fresh = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            let idle = HostTcpSocket::subscribe(&mut guest, fresh)?;
            let waits = crate::waits::count_waits();
            guest.block(idle)?;
            let idle_waits = waits.load(std::sync::atomic::Ordering::SeqCst);
            let socket = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            guest
                .start_connect(again(&socket), again(&network), ipv4((127, 0, 0, 1), port))
                .into_answer()?
                .expect("the endpoint names the listener");
            let connecting = HostTcpSocket::subscribe(&mut guest, again(&socket))?;
            guest.block(again(&connecting))?;
            let (_, output) = guest
                .finish_connect(again(&socket))
                .into_answer()?
                .expect("the listener accepts");
            // The host takes nothing more, so the stream stays without room and
            // a wait for room would hold; the pollable answers anyway once
            // connected.
            stack.fill();
            fill_output(&mut guest, &output)?;
            let waits = crate::waits::count_waits();
            let connected = HostTcpSocket::subscribe(&mut guest, again(&socket))?;
            guest.block(again(&connected))?;
            guest.block(again(&connecting))?;
            Ok::<_, wasmtime::Error>((idle_waits, waits.load(std::sync::atomic::Ordering::SeqCst)))
        });
        assert!(
            matches!(answered, Ok((0, 0))),
            "pollable.block on a fresh socket's subscribe, on a connected socket's whose stream \
             has no room, and again on the one taken while it connected, must answer without \
             waiting; got {answered:?} as (Ok of) the waits each made"
        );
    }

    // @behavior NW-179
    #[test]
    fn a_keepalive_time_rounds_a_part_of_a_second_up() {
        let (mut guest, _listener) = guest_and_listener();
        let socket = guest
            .create_tcp_socket(IpAddressFamily::Ipv4)
            .into_answer()
            .unwrap()
            .expect("a network makes a socket");
        let mut set_and_read = |idle: u64, interval: u64| {
            guest
                .set_keep_alive_idle_time(again(&socket), idle)
                .into_answer()
                .unwrap()
                .expect("a fresh socket takes the idle time");
            guest
                .set_keep_alive_interval(again(&socket), interval)
                .into_answer()
                .unwrap()
                .expect("a fresh socket takes the interval");
            (
                guest
                    .keep_alive_idle_time(again(&socket))
                    .into_answer()
                    .unwrap(),
                guest
                    .keep_alive_interval(again(&socket))
                    .into_answer()
                    .unwrap(),
            )
        };
        assert_eq!(
            [
                set_and_read(1_500_000_000, 500_000_000),
                set_and_read(2_000_000_000, 1)
            ],
            [
                (Ok(2_000_000_000), Ok(1_000_000_000)),
                (Ok(2_000_000_000), Ok(1_000_000_000))
            ],
            "tcp-socket keep-alive times of 1.5 s and 0.5 s must read back 2 s and 1 s, and whole \
             seconds unchanged, as wasmtime's pass through rustix, which rounds a part of a \
             second up"
        );
    }

    // @behavior NW-092
    #[test]
    fn a_write_past_the_last_check_write_permit_traps() {
        let (mut guest, listener) = guest_and_listener();
        let port = listener.local_addr().unwrap().port();
        let started = Instant::now();
        let (permitted, within, past) = run_task(Some(started + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let (_, _, output) = connect_loopback(&mut guest, &network, port)?;
            let permitted = guest
                .check_write(again(&output))
                .into_answer()?
                .expect("a connected stream permits");
            let within =
                HostOutputStream::write(&mut guest, again(&output), vec![b'x']).into_answer();
            let past =
                HostOutputStream::write(&mut guest, again(&output), vec![b'x']).into_answer();
            Ok::<_, wasmtime::Error>((permitted, within.is_ok(), past.is_err()))
        })
        .expect("the connect answers");
        assert!(
            permitted > 1 && within && past,
            "output-stream.write of one byte of what check-write permitted must succeed, and \
             another byte without another check-write must trap, as a permit is for the next \
             write only"
        );
    }

    // @behavior NW-288
    #[test]
    fn a_socket_answers_the_family_it_was_made_for() {
        let (mut guest, _listener) = guest_and_listener();
        let tcp = guest
            .create_tcp_socket(IpAddressFamily::Ipv4)
            .into_answer()
            .expect("create-tcp-socket answers the guest")
            .expect("a network makes a socket");
        let udp = guest
            .create_udp_socket(IpAddressFamily::Ipv4)
            .into_answer()
            .expect("create-udp-socket answers the guest")
            .expect("a network makes a socket");
        let families = (
            HostTcpSocket::address_family(&mut guest, again(&tcp)).unwrap(),
            HostUdpSocket::address_family(&mut guest, again(&udp)).unwrap(),
        );
        assert!(
            matches!(families, (IpAddressFamily::Ipv4, IpAddressFamily::Ipv4)),
            "address-family of a TCP and a UDP socket made for IPv4 must each answer IPv4; got \
             {families:?}"
        );
    }

    // @behavior NW-285
    #[test]
    fn a_skip_discards_what_a_read_would_answer() {
        let (mut guest, listener) = guest_and_listener();
        let port = listener.local_addr().unwrap().port();
        let (skipped, rest) = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let (_, input, _) = connect_loopback(&mut guest, &network, port)?;
            let (mut peer, _) = listener.accept().unwrap();
            std::io::Write::write_all(&mut peer, b"hello")?;
            let mut skipped = 0;
            while skipped < 3 {
                skipped += guest
                    .blocking_skip(again(&input), 3 - skipped)
                    .into_answer()?
                    .expect("the bytes arrive");
            }
            let mut rest = Vec::new();
            while rest.len() < 2 {
                rest.extend(
                    guest
                        .blocking_read(again(&input), 8)
                        .into_answer()?
                        .expect("the bytes arrive"),
                );
            }
            Ok::<_, wasmtime::Error>((skipped, rest))
        })
        .expect("the connect answers");
        assert_eq!(
            (skipped, rest.as_slice()),
            (3, &b"lo"[..]),
            "input-stream.blocking-skip of three of the five bytes a peer sent must answer three, \
             and a read after it the last two"
        );
    }

    // @behavior NW-286
    #[test]
    fn a_splice_moves_what_one_stream_holds_into_another() {
        let (mut guest, listener) = guest_and_listener();
        let port = listener.local_addr().unwrap().port();
        let (moved, echoed) = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let (_, input, output) = connect_loopback(&mut guest, &network, port)?;
            let (mut peer, _) = listener.accept().unwrap();
            std::io::Write::write_all(&mut peer, b"abc")?;
            let mut moved = 0;
            while moved < 3 {
                moved += guest
                    .blocking_splice(again(&output), again(&input), 64)
                    .into_answer()?
                    .expect("the bytes move");
            }
            peer.set_read_timeout(Some(MAX_WAIT))?;
            let mut echoed = [0; 3];
            std::io::Read::read_exact(&mut peer, &mut echoed)?;
            Ok::<_, wasmtime::Error>((moved, echoed))
        })
        .expect("the connect answers");
        assert_eq!(
            (moved, &echoed),
            (3, b"abc"),
            "output-stream.blocking-splice of a socket's input into its output, asking for more \
             than the three bytes its peer sent, must answer three and send them back"
        );
    }

    // @behavior NW-287
    #[test]
    fn zeroes_are_written_as_bytes_are() {
        let (mut guest, listener) = guest_and_listener();
        let port = listener.local_addr().unwrap().port();
        let (past_permit, past_cap, read) = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let (_, _, output) = connect_loopback(&mut guest, &network, port)?;
            let (mut peer, _) = listener.accept().unwrap();
            let permit = guest
                .check_write(again(&output))
                .into_answer()?
                .expect("a connected stream permits");
            let past_permit = guest
                .write_zeroes(again(&output), permit + 1)
                .into_answer()
                .is_err();
            let past_cap = guest
                .blocking_write_zeroes_and_flush(again(&output), u64::MAX)
                .into_answer()
                .is_err();
            guest
                .blocking_write_zeroes_and_flush(again(&output), 3)
                .into_answer()?
                .expect("the zeroes leave");
            peer.set_read_timeout(Some(MAX_WAIT))?;
            let mut read = [1; 3];
            std::io::Read::read_exact(&mut peer, &mut read)?;
            Ok::<_, wasmtime::Error>((past_permit, past_cap, read))
        })
        .expect("the connect answers");
        assert_eq!(
            (past_permit, past_cap, read),
            (true, true, [0; 3]),
            "output-stream.write-zeroes past the check-write permit and \
             blocking-write-zeroes-and-flush of more than 4096 must trap, and three blocking \
             zeroes must reach the peer"
        );
    }

    // @behavior NW-159
    #[test]
    fn an_empty_write_leaves_the_check_write_permit() {
        let (mut guest, listener) = guest_and_listener();
        let port = listener.local_addr().unwrap().port();
        let started = Instant::now();
        let (empty, byte) = run_task(Some(started + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let (_, _, output) = connect_loopback(&mut guest, &network, port)?;
            guest
                .check_write(again(&output))
                .into_answer()?
                .expect("a connected stream permits");
            let empty =
                HostOutputStream::write(&mut guest, again(&output), Vec::new()).into_answer();
            let byte =
                HostOutputStream::write(&mut guest, again(&output), vec![b'x']).into_answer();
            Ok::<_, wasmtime::Error>((empty.is_ok(), byte.is_ok()))
        })
        .expect("the connect answers");
        assert_eq!(
            (empty, byte),
            (true, true),
            "output-stream.write of no bytes must succeed and leave the check-write permit, so \
             one byte after it still writes, as wasmtime's write does"
        );
    }

    // @behavior NW-171
    #[test]
    fn a_write_the_socket_no_longer_takes_whole_fails() {
        let (mut guest, listener) = guest_and_listener();
        let port = listener.local_addr().unwrap().port();
        let started = Instant::now();
        let written = run_task(Some(started + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let (socket, _, output) = connect_loopback(&mut guest, &network, port)?;
            let permit = guest
                .check_write(again(&output))
                .into_answer()?
                .expect("a connected stream permits");
            HostTcpSocket::set_send_buffer_size(&mut guest, again(&socket), 1)
                .into_answer()?
                .expect("a connected socket takes a send buffer size");
            let written = HostOutputStream::write(
                &mut guest,
                again(&output),
                vec![0; usize::try_from(permit).expect("a permit fits memory")],
            )
            .into_answer()?;
            let after = guest.check_write(again(&output)).into_answer()?;
            Ok::<_, wasmtime::Error>((written.is_ok(), matches!(after, Err(StreamError::Closed))))
        })
        .expect("the calls answer");
        // The guest's end closes with it, so the peer reads every byte that
        // left before its end arrives.
        drop(guest);
        let (mut peer, _) = listener.accept().expect("the listener accepts");
        peer.set_read_timeout(Some(MAX_WAIT)).unwrap();
        let mut heard = Vec::new();
        std::io::Read::read_to_end(&mut peer, &mut heard)
            .expect("the peer must hear the guest's end once the guest is gone");
        assert_eq!(
            (written, heard.len()),
            ((false, true), 0),
            "output-stream.write of the whole check-write permit after the guest shrank the \
             socket's send buffer must fail before any byte leaves, rather than send the peer \
             part of it, and the next check-write must answer closed, as io.wit closes a stream \
             past last-operation-failed"
        );
    }

    /// Bytes a stream carries from offset `from`, each standing for its
    /// offset, so a gap or a reorder shows in what the peer reads.
    fn offset_pattern(from: usize, len: usize) -> Vec<u8> {
        (0..=250u8).cycle().skip(from % 251).take(len).collect()
    }

    // @behavior S-209
    #[test]
    fn a_socket_queue_takes_none_of_the_memory_budget() {
        let limit = 1 << 20;
        let (guest, listener) = guest_and_listener_within(limit);
        let port = listener.local_addr().unwrap().port();
        let (mut store, instance) = instantiate(guest);
        store.limiter(
            |state: &mut Invocation| -> &mut dyn wasmtime::ResourceLimiter { state.limiter_mut() },
        );
        let deadline = Instant::now() + MAX_WAIT;
        let input = run_task(Some(deadline), || {
            let guest = store.data_mut();
            let network = guest.instance_network()?;
            let (_, input, _) = connect_loopback(guest, &network, port)?;
            Ok::<_, wasmtime::Error>(input)
        })
        .expect("the socket connects");
        let (mut peer, _) = listener.accept().expect("the listener accepts");
        std::io::Write::write_all(&mut peer, &offset_pattern(0, 64 * 1024)).unwrap();
        run_task(Some(deadline), || {
            let guest = store.data_mut();
            let readable = HostInputStream::subscribe(guest, again(&input))?;
            guest.block(again(&readable))?;
            HostPollable::drop(guest, owned(&readable))
        })
        .expect("the bytes arrive");
        store.data().memory_budget().arm(0);
        let pages = i32::try_from(limit / 65536).expect("a page count");
        let grown = matches!(
            call::<(i32,), (i32,)>(&mut store, &instance, "grow", (pages,)),
            Ok((before,)) if before >= 0
        );
        let held = store
            .data_mut()
            .read(again(&input), 64 * 1024)
            .into_answer()
            .unwrap()
            .map_or(0, |bytes| bytes.len());
        assert!(
            grown && held > 0,
            "a guest whose socket queue holds bytes its peer sent must still grow its memory by \
             its whole 1 MiB memory_limit; grown {grown}, the queue held {held} bytes"
        );
    }

    /// What `peer` reads up to its end, failing past ten seconds, so a stream
    /// that never ends fails rather than hangs.
    fn read_to_end(peer: &mut std::net::TcpStream) -> Vec<u8> {
        peer.set_read_timeout(Some(MAX_WAIT)).unwrap();
        let mut got = Vec::new();
        std::io::Read::read_to_end(peer, &mut got).expect(
            "the peer must read the stream to its end within ten seconds; a timeout means \
                 the guest's end never closed, so check that the test drops or shuts its socket",
        );
        got
    }

    // @behavior NW-245
    #[test]
    fn an_output_stream_permits_what_the_send_buffer_has_left() {
        let (mut guest, listener) = guest_and_listener();
        let port = listener.local_addr().unwrap().port();
        let sndbuf = kobako_runtime::net::MAX_SOCKET_BUFFER as u64;
        let sent = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let (socket, _, output) = connect_loopback(&mut guest, &network, port)?;
            let first = offset_pattern(0, 1024);
            HostOutputStream::write(&mut guest, again(&output), Vec::new())
                .into_answer()?
                .expect("an empty write succeeds");
            let permit = guest
                .check_write(again(&output))
                .into_answer()?
                .expect("a connected stream permits");
            let mut sent = first.clone();
            HostOutputStream::write(&mut guest, again(&output), first)
                .into_answer()?
                .expect("a write within the permit succeeds");
            let rest = guest
                .check_write(again(&output))
                .into_answer()?
                .expect("a connected stream permits");
            let more = offset_pattern(
                sent.len(),
                usize::try_from(rest).expect("a permit fits memory"),
            );
            sent.extend_from_slice(&more);
            HostOutputStream::write(&mut guest, again(&output), more)
                .into_answer()?
                .expect("a write of the permit succeeds");
            guest
                .shutdown(again(&socket), ShutdownType::Send)
                .into_answer()?
                .expect("a connected socket shuts its send side");
            assert!(
                permit > 1024 && permit <= sndbuf,
                "check-write on a connected TCP output stream must permit what its {sndbuf}-byte \
                 send buffer has left; permitted {permit}"
            );
            Ok::<_, wasmtime::Error>(sent)
        })
        .expect("the calls answer");
        let (mut peer, _) = listener.accept().expect("the listener accepts");
        let got = read_to_end(&mut peer);
        assert!(
            got == sent,
            "writing every byte check-write permits on a TCP output stream with a {sndbuf}-byte \
             send buffer must reach the peer whole and in order; the peer read {} of {}",
            got.len(),
            sent.len()
        );
    }

    // @behavior NW-247
    #[test]
    fn an_output_stream_polls_unready_while_it_permits_nothing() {
        let (mut guest, listener) = guest_and_listener();
        let port = listener.local_addr().unwrap().port();
        let deadline = Instant::now() + MAX_WAIT;
        let (socket, output, writable, mut written) = run_task(Some(deadline), || {
            let network = guest.instance_network()?;
            let (socket, _, output) = connect_loopback(&mut guest, &network, port)?;
            let writable = HostOutputStream::subscribe(&mut guest, again(&output))?;
            let now = guest.subscribe_duration(0)?;
            let mut written = 0;
            while Instant::now() < deadline {
                let permit = guest
                    .check_write(again(&output))
                    .into_answer()?
                    .expect("an open stream permits");
                let permit = usize::try_from(permit).expect("a permit fits memory");
                if permit > 0 {
                    HostOutputStream::write(
                        &mut guest,
                        again(&output),
                        offset_pattern(written, permit),
                    )
                    .into_answer()?
                    .expect("a write of the permit succeeds");
                    written += permit;
                    continue;
                }
                let ready = guest.poll(vec![again(&writable), again(&now)])?;
                if !ready.contains(&0) {
                    return Ok::<_, wasmtime::Error>((socket, output, writable, written));
                }
            }
            panic!(
                "a TCP output stream whose peer never reads must come to permit nothing and poll \
                 unready within {MAX_WAIT:?}; wrote {written}"
            );
        })
        .expect("the calls answer");
        let reader = std::thread::spawn(move || {
            let (mut peer, _) = listener.accept().expect("the listener accepts");
            read_to_end(&mut peer)
        });
        let resumed = run_task(Some(deadline), || {
            guest.block(again(&writable))?;
            let resumed = guest
                .check_write(again(&output))
                .into_answer()?
                .expect("an open stream permits");
            let end = written + 200_000;
            while written < end {
                let permit = guest
                    .check_write(again(&output))
                    .into_answer()?
                    .expect("an open stream permits");
                let permit = usize::try_from(permit).expect("a permit fits memory");
                if permit == 0 {
                    guest.block(again(&writable))?;
                    continue;
                }
                let take = permit.min(end - written);
                HostOutputStream::write(&mut guest, again(&output), offset_pattern(written, take))
                    .into_answer()?
                    .expect("a write of the permit succeeds");
                written += take;
            }
            guest
                .shutdown(again(&socket), ShutdownType::Send)
                .into_answer()?
                .expect("a connected socket shuts its send side");
            Ok::<_, wasmtime::Error>(resumed)
        })
        .expect("the calls answer");
        let got = reader.join().expect("the peer reads");
        assert!(
            resumed > 0 && got == offset_pattern(0, written),
            "a TCP output stream that polled unready for want of send buffer must become ready once \
             the peer reads, then permit again, and every byte written must reach the peer in \
             order; permitted {resumed} once ready, the peer read {} of {written}",
            got.len()
        );
    }

    // @behavior NW-182
    #[test]
    fn a_blocking_flush_after_the_send_side_shut_answers_closed() {
        let (mut guest, listener) = guest_and_listener();
        let port = listener.local_addr().unwrap().port();
        let started = Instant::now();
        let answers = run_task(Some(started + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let (socket, _, output) = connect_loopback(&mut guest, &network, port)?;
            guest
                .shutdown(again(&socket), ShutdownType::Send)
                .into_answer()?
                .expect("a connected socket shuts its send side");
            let nothing = guest
                .blocking_write_and_flush(again(&output), Vec::new())
                .into_answer()?;
            Ok::<_, wasmtime::Error>(matches!(nothing, Err(StreamError::Closed)))
        });
        assert!(
            matches!(answers, Ok(true)),
            "output-stream.blocking-write-and-flush of no bytes after tcp-socket.shutdown of the \
             send side must answer closed, as wasmtime's first asks the stream for room, not \
             {answers:?}"
        );
    }

    // @behavior NW-229
    #[test]
    fn a_blocking_flush_after_the_send_side_shut_answers_closed_though_bytes_wait() {
        let (mut guest, listener, stack) = guest_filling_host_send_buffer();
        let port = listener.local_addr().unwrap().port();
        let answers = run_task(Some(Instant::now() + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let socket = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            HostTcpSocket::set_send_buffer_size(&mut guest, again(&socket), 4096)
                .into_answer()?
                .expect("a socket takes a send buffer");
            guest
                .start_connect(again(&socket), again(&network), ipv4((127, 0, 0, 1), port))
                .into_answer()?
                .expect("the endpoint names the listener");
            let connecting = HostTcpSocket::subscribe(&mut guest, again(&socket))?;
            guest.block(again(&connecting))?;
            let (_, output) = guest
                .finish_connect(again(&socket))
                .into_answer()?
                .expect("the listener accepts");
            let (_peer, _) = listener.accept().unwrap();
            // The host takes nothing more and the peer reads nothing, so
            // what the socket queues cannot leave.
            stack.fill();
            fill_output(&mut guest, &output)?;
            guest
                .shutdown(again(&socket), ShutdownType::Send)
                .into_answer()?
                .expect("a connected socket shuts its send side");
            let waits = crate::waits::count_waits();
            let nothing = guest
                .blocking_write_and_flush(again(&output), Vec::new())
                .into_answer()?;
            Ok::<_, wasmtime::Error>((
                matches!(nothing, Err(StreamError::Closed)),
                waits.load(std::sync::atomic::Ordering::SeqCst),
            ))
        });
        assert!(
            matches!(answers, Ok((true, 0))),
            "output-stream.blocking-write-and-flush of no bytes after tcp-socket.shutdown of the \
             send side, with bytes queued that the peer never reads, must answer closed without \
             waiting, as wasmtime asks the stream for room before it waits; got {answers:?} as \
             (Ok of) whether it answered closed and the waits it made"
        );
    }

    // @behavior NW-186
    #[test]
    fn a_shutdown_of_the_receive_side_closes_the_input_stream() {
        let (mut guest, listener) = guest_and_listener();
        let port = listener.local_addr().unwrap().port();
        let started = Instant::now();
        let answers = run_task(Some(started + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let socket = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            guest
                .start_connect(again(&socket), again(&network), ipv4((127, 0, 0, 1), port))
                .into_answer()?
                .expect("the endpoint names the listener");
            let connecting = HostTcpSocket::subscribe(&mut guest, again(&socket))?;
            guest.block(again(&connecting))?;
            let (input, _) = guest
                .finish_connect(again(&socket))
                .into_answer()?
                .expect("the listener accepts");
            let (mut peer, _) = listener.accept().expect("the listener accepts");
            std::io::Write::write_all(&mut peer, b"queued").expect("the peer sends");
            let readable = HostInputStream::subscribe(&mut guest, again(&input))?;
            guest.block(again(&readable))?;
            guest
                .shutdown(again(&socket), ShutdownType::Receive)
                .into_answer()?
                .expect("a connected socket shuts its receive side");
            let read = guest.read(again(&input), 16).into_answer()?;
            Ok::<_, wasmtime::Error>(matches!(read, Err(StreamError::Closed)))
        });
        assert!(
            matches!(answers, Ok(true)),
            "input-stream.read after tcp-socket.shutdown of the receive side must answer closed, \
             though bytes were queued, as tcp.wit closes the input stream and discards its queue, \
             not {answers:?}"
        );
    }

    // @behavior NW-171
    #[test]
    fn a_closed_output_streams_pollable_is_ready_at_once() {
        let mut guest = network_guest(egress::Endpoint::new("127.0.0.1", 80).unwrap());
        // A refused lookup's file never polls writable, so only the stream's
        // own closed state can make its pollable ready.
        let lookup = guest
            .wasi()
            .resolve("unnamed.test")
            .expect("the lookup answers");
        let file = Arc::new(Mutex::new(lookup.alloc_file(guest.wasi().cred())));
        let output: Resource<OutputStream> = guest
            .table_mut()
            .push(io::OutputStream::new(io::Stream::File(file)))
            .unwrap();
        let pollable = HostOutputStream::subscribe(&mut guest, again(&output)).unwrap();
        let ready =
            |guest: &mut Invocation| guest.table_mut().get(&pollable).unwrap().is_ready(None);
        let open = ready(&mut guest);
        guest
            .table_mut()
            .get(&output)
            .unwrap()
            .closed
            .store(true, Ordering::Release);
        assert_eq!(
            (open, ready(&mut guest)),
            (false, true),
            "output-stream.subscribe of a stream that cannot take a write must not be ready, and \
             once the stream is closed it must be ready at once, as io.wit has a closed stream's \
             pollable"
        );
    }

    // @behavior NW-160
    #[test]
    fn a_connecting_socket_answers_its_state_before_a_zero_buffer_size() {
        let (mut guest, listener) = guest_and_listener();
        let port = listener.local_addr().unwrap().port();
        let answers = (|| {
            let network = guest.instance_network()?;
            let socket = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            guest
                .start_connect(again(&socket), again(&network), ipv4((127, 0, 0, 1), port))
                .into_answer()?
                .expect("the endpoint names the listener");
            Ok::<_, wasmtime::Error>((
                HostTcpSocket::set_receive_buffer_size(&mut guest, again(&socket), 0)
                    .into_answer()?,
                HostTcpSocket::set_send_buffer_size(&mut guest, again(&socket), 0).into_answer()?,
            ))
        })()
        .expect("the connect starts");
        assert_eq!(
            answers,
            (Err(ErrorCode::InvalidState), Err(ErrorCode::InvalidState)),
            "tcp-socket set-receive-buffer-size and set-send-buffer-size of zero on a socket \
             still connecting must answer invalid-state, as wasmtime reads the socket before \
             the size"
        );
    }

    // @behavior NW-084
    #[test]
    fn a_datagram_past_what_udp_carries_answers_datagram_too_large() {
        let peer = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = peer.local_addr().unwrap().port();
        let mut guest = network_guest(
            egress::Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_protocol(egress::Protocol::Udp),
        );
        let started = Instant::now();
        let sent = run_task(Some(started + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let socket = guest
                .create_udp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            let any = ipv4((0, 0, 0, 0), 0);
            HostUdpSocket::start_bind(&mut guest, again(&socket), again(&network), any)
                .into_answer()?
                .expect("an ephemeral bind is the implicit one");
            HostUdpSocket::finish_bind(&mut guest, again(&socket))
                .into_answer()?
                .expect("the bind settles");
            let peer_address = ipv4((127, 0, 0, 1), port);
            let (_, outgoing) = guest
                .stream(again(&socket), Some(peer_address))
                .into_answer()?
                .expect("the udp endpoint names the peer");
            let room = HostOutgoingDatagramStream::subscribe(&mut guest, again(&outgoing))?;
            guest.block(again(&room))?;
            guest
                .check_send(again(&outgoing))
                .into_answer()?
                .expect("the stream with room permits a datagram");
            let sent = HostOutgoingDatagramStream::send(
                &mut guest,
                again(&outgoing),
                vec![OutgoingDatagram {
                    data: vec![0; MAX_DATAGRAM + 1],
                    remote_address: None,
                }],
            )
            .into_answer()?;
            let elsewhere = ipv4((127, 0, 0, 2), port);
            guest
                .check_send(again(&outgoing))
                .into_answer()?
                .expect("the stream with room permits a datagram");
            let misaddressed = HostOutgoingDatagramStream::send(
                &mut guest,
                again(&outgoing),
                vec![OutgoingDatagram {
                    data: vec![0; MAX_DATAGRAM + 1],
                    remote_address: Some(elsewhere),
                }],
            )
            .into_answer()?;
            Ok::<_, wasmtime::Error>((sent, misaddressed))
        })
        .expect("the send answers");
        assert!(
            matches!(
                sent,
                (
                    Err(ErrorCode::DatagramTooLarge),
                    Err(ErrorCode::DatagramTooLarge)
                )
            ),
            "outgoing-datagram-stream.send of one byte past what IPv4 UDP carries must answer \
             datagram-too-large, as udp_sendmsg answers EMSGSIZE, even to an address other than \
             the peer, as wasmtime judges the size first, not {sent:?}"
        );
    }

    // @behavior NW-072
    #[test]
    fn a_datagram_send_past_its_permit_traps() {
        let peer = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = peer.local_addr().unwrap().port();
        let mut guest = network_guest(
            egress::Endpoint::new("127.0.0.1", port)
                .unwrap()
                .with_protocol(egress::Protocol::Udp),
        );
        let ping = || {
            vec![OutgoingDatagram {
                data: b"ping".to_vec(),
                remote_address: None,
            }]
        };
        let (unpermitted, permit, sent, spent) = run_task(
            Some(Instant::now() + MAX_WAIT),
            || -> wasmtime::Result<_> {
                let network = guest.instance_network()?;
                let socket = guest
                    .create_udp_socket(IpAddressFamily::Ipv4)
                    .into_answer()?
                    .expect("a network makes a socket");
                HostUdpSocket::start_bind(
                    &mut guest,
                    again(&socket),
                    again(&network),
                    IpSocketAddress::Ipv4(Ipv4SocketAddress {
                        port: 0,
                        address: (0, 0, 0, 0),
                    }),
                )
                .into_answer()?
                .expect("an ephemeral bind is the implicit one");
                HostUdpSocket::finish_bind(&mut guest, again(&socket))
                    .into_answer()?
                    .expect("the bind settles");
                let (_incoming, outgoing) = guest
                    .stream(
                        again(&socket),
                        Some(IpSocketAddress::Ipv4(Ipv4SocketAddress {
                            port,
                            address: (127, 0, 0, 1),
                        })),
                    )
                    .into_answer()?
                    .expect("the udp endpoint names the peer");
                let room = HostOutgoingDatagramStream::subscribe(&mut guest, again(&outgoing))?;
                guest.block(again(&room))?;
                let unpermitted =
                    HostOutgoingDatagramStream::send(&mut guest, again(&outgoing), ping())
                        .into_answer()
                        .is_err();
                let permit = guest.check_send(again(&outgoing)).into_answer()?;
                let sent = HostOutgoingDatagramStream::send(&mut guest, again(&outgoing), ping())
                    .into_answer()?;
                let spent = HostOutgoingDatagramStream::send(&mut guest, again(&outgoing), ping())
                    .into_answer()
                    .is_err();
                wasmtime::Result::Ok((unpermitted, permit, sent, spent))
            },
        )
        .expect("the socket streams with its peer");
        assert_eq!(
            (unpermitted, permit, sent, spent),
            (true, Ok(16), Ok(1), true),
            "outgoing-datagram-stream.send must trap before any check-send and once its permit \
             is spent, and send what check-send permitted, sixteen while the queue has room"
        );
    }

    // @behavior NW-073
    #[test]
    fn a_blocking_write_past_4096_bytes_traps() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut guest = loopback_guest(listener.local_addr().unwrap().port());
        let answers = run_task(
            Some(Instant::now() + MAX_WAIT),
            || -> wasmtime::Result<_> {
                let socket = guest
                    .create_tcp_socket(IpAddressFamily::Ipv4)
                    .into_answer()?
                    .expect("a network makes a socket");
                let network = guest.instance_network()?;
                let remote = ipv4((127, 0, 0, 1), listener.local_addr().unwrap().port());
                guest
                    .start_connect(again(&socket), again(&network), remote)
                    .into_answer()?
                    .expect("an endpoint names the address");
                let connecting = HostTcpSocket::subscribe(&mut guest, again(&socket))?;
                guest.block(again(&connecting))?;
                let (_input, output) = guest
                    .finish_connect(again(&socket))
                    .into_answer()?
                    .expect("the listener accepts");
                let past = guest
                    .blocking_write_and_flush(again(&output), vec![0; 4097])
                    .into_answer()
                    .is_err();
                let within = guest
                    .blocking_write_and_flush(again(&output), vec![0; 4096])
                    .into_answer()
                    .map(|answer| answer.is_ok())?;
                wasmtime::Result::Ok((past, within))
            },
        )
        .expect("the socket connects");
        assert_eq!(
            answers,
            (true, true),
            "output-stream.blocking-write-and-flush must trap on 4097 bytes, as io.wit bounds it, \
             and write 4096"
        );
    }

    // @behavior NW-023
    #[test]
    fn a_frozen_clock_beside_a_socket_elapses_in_host_time() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut guest = loopback_guest(listener.local_addr().unwrap().port());
        let started = Instant::now();
        let answer = run_task(Some(started + MAX_WAIT), || {
            let socket = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("a network makes a socket");
            let network = guest.instance_network()?;
            let remote = ipv4((127, 0, 0, 1), listener.local_addr().unwrap().port());
            guest
                .start_connect(again(&socket), again(&network), remote)
                .into_answer()?
                .expect("an endpoint names the address");
            let connecting = HostTcpSocket::subscribe(&mut guest, again(&socket))?;
            guest.block(again(&connecting))?;
            let (input, _output) = guest
                .finish_connect(again(&socket))
                .into_answer()?
                .expect("the listener accepts");
            let silent = HostInputStream::subscribe(&mut guest, again(&input))?;
            let clock = guest.subscribe_duration(50_000_000)?;
            guest.poll(vec![silent, clock])
        })
        .expect("the poll answers");
        let spent = started.elapsed();
        assert!(
            answer == vec![1] && spent >= Duration::from_millis(50),
            "poll of a silent socket beside fifty milliseconds of subscribe-duration at the \
             hermetic profile must answer the clock once they pass, got {answer:?} after \
             {spent:?}"
        );
    }

    // @behavior NW-069
    #[test]
    fn a_socket_past_the_open_file_limit_answers_new_socket_limit() {
        let endpoint = egress::Endpoint::new("127.0.0.1", 9)
            .unwrap()
            .with_protocol(egress::Protocol::Tcp);
        let mut guest = limited_network_guest([endpoint], Some(3));
        assert_eq!(
            (
                guest
                    .create_tcp_socket(IpAddressFamily::Ipv4)
                    .into_answer()
                    .ok()
                    .and_then(|answer| answer.err()),
                guest
                    .create_udp_socket(IpAddressFamily::Ipv4)
                    .into_answer()
                    .ok()
                    .and_then(|answer| answer.err()),
            ),
            (
                Some(ErrorCode::NewSocketLimit),
                Some(ErrorCode::NewSocketLimit)
            ),
            "create-tcp-socket and create-udp-socket with the open file limit filled by the \
             standard streams must answer new-socket-limit, not trap"
        );
    }

    // @behavior NW-146
    #[test]
    fn a_lookup_past_the_open_file_limit_answers_an_error() {
        let endpoint = egress::Endpoint::new("example.com", 80).unwrap();
        let mut guest = limited_network_guest([endpoint], Some(3));
        let network = guest.instance_network().unwrap();
        let lookup = guest
            .resolve_addresses(again(&network), "example.com".to_string())
            .into_answer()
            .ok()
            .and_then(|answer| answer.err());
        assert_eq!(
            lookup,
            Some(ErrorCode::NewSocketLimit),
            "resolve-addresses with the open file limit filled by the standard streams must \
             answer new-socket-limit, not trap"
        );
    }

    // @behavior NW-069
    #[test]
    fn a_socket_with_one_file_left_connects_and_hands_out_its_streams() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let endpoint = egress::Endpoint::new("127.0.0.1", port)
            .unwrap()
            .with_protocol(egress::Protocol::Tcp)
            .with_addresses(vec![egress::Addresses::Local]);
        let mut guest = limited_network_guest([endpoint], Some(4));
        let started = Instant::now();
        let connected = run_task(Some(started + MAX_WAIT), || {
            let network = guest.instance_network()?;
            let socket = guest
                .create_tcp_socket(IpAddressFamily::Ipv4)
                .into_answer()?
                .expect("one file is left for the socket");
            let remote = ipv4((127, 0, 0, 1), port);
            guest
                .start_connect(again(&socket), again(&network), remote)
                .into_answer()?
                .expect("the endpoint names the listener");
            let connecting = HostTcpSocket::subscribe(&mut guest, again(&socket))?;
            guest.block(again(&connecting))?;
            Ok::<_, wasmtime::Error>(guest.finish_connect(again(&socket)).into_answer()?.is_ok())
        });
        assert!(
            matches!(connected, Ok(true)),
            "a TCP socket made with one file left under the open file limit must connect and \
             hand out its streams, as Linux's connect takes no fd, not {connected:?}"
        );
    }

    // @behavior NW-230
    #[test]
    fn a_stream_failure_downcasts_to_the_code_a_socket_call_answers() {
        let (mut store, _) = guest(Profile::Hermetic, None);
        let guest = store.data_mut();
        let failure = guest
            .table_mut()
            .push(io::Error(Errno::ConnectionReset))
            .unwrap();
        let code = guest.network_error_code(again(&failure)).unwrap();
        let described = guest.to_debug_string(failure).unwrap();
        assert_eq!(
            (code, described.as_str()),
            (Some(ErrorCode::ConnectionReset), "ECONNRESET"),
            "network-error-code on a stream's ECONNRESET must answer connection-reset, as a socket \
             call's failure does, while to-debug-string still names it for people"
        );
    }

    // @behavior RT-348
    #[test]
    fn a_drop_of_a_handle_as_another_kind_traps() {
        let (mut store, instance) = guest(Profile::Hermetic, None);
        let (pollable,) =
            call::<(i64,), (i32,)>(&mut store, &instance, "subscribe", (0,)).expect("a pollable");
        let wrong = call::<(i32,), ()>(&mut store, &instance, "drop-network", (pollable,)).is_err();
        let table = store.data_mut().table_mut();
        let kept = (1..64).any(|rep| table.get(&Resource::<Pollable>::new_borrow(rep)).is_ok());
        assert!(
            wrong && kept,
            "a guest's network drop of a pollable handle must trap and leave the pollable held"
        );
    }

    // @behavior RT-348
    #[test]
    fn a_handle_of_another_kind_where_a_network_is_taken_traps() {
        let (mut store, instance) = guest(Profile::Hermetic, None);
        let (pollable,) =
            call::<(i64,), (i32,)>(&mut store, &instance, "subscribe", (0,)).expect("a pollable");
        let answer = call::<(i32, i32), ()>(&mut store, &instance, "resolve", (pollable, 0));
        assert!(
            answer.is_err(),
            "resolve-addresses handed a pollable where its network is taken must trap, not \
             answer an error-code"
        );
    }

    /// Assert that a guest at `profile` finds no preopened directory, no
    /// environment variable, and no socket it can make.
    fn assert_grants_no_ambient_resource(profile: Profile) {
        let mut guest = invocation(profile);
        let preopens = guest.get_directories().expect("the preopens answer").len();
        let environment = guest.get_environment().expect("the environment answers");
        let socket = guest
            .create_tcp_socket(IpAddressFamily::Ipv4)
            .into_answer()
            .expect("create-tcp-socket answers the guest");
        assert!(
            preopens == 0
                && environment.is_empty()
                && matches!(socket, Err(ErrorCode::AccessDenied)),
            "a {profile:?} guest must find no directory in wasi:filesystem/preopens, no variable \
             in wasi:cli/environment, and create-tcp-socket with no Grant answering \
             access-denied; got {preopens} preopens and {environment:?}"
        );
    }

    // @behavior RT-067
    #[test]
    fn hermetic_grants_no_ambient_resource() {
        assert_grants_no_ambient_resource(Profile::Hermetic);
    }

    // @behavior RT-067
    #[test]
    fn permissive_grants_no_ambient_resource() {
        assert_grants_no_ambient_resource(Profile::Permissive);
    }

    fn ipv6(address: (u16, u16, u16, u16, u16, u16, u16, u16)) -> IpSocketAddress {
        IpSocketAddress::Ipv6(Ipv6SocketAddress {
            port: 80,
            flow_info: 0,
            address,
            scope_id: 0,
        })
    }

    #[test]
    fn an_ipv6_socket_takes_only_an_address_that_embeds_no_ipv4_one() {
        let taken = [
            ipv6((0, 0, 0, 0, 0, 0, 0, 1)),
            ipv6((0, 0, 0, 0, 0, 0, 0, 0)),
            ipv6((0x2001, 0xdb8, 0, 0, 0, 0, 0, 1)),
            ipv6((0, 0, 0, 0, 0, 0xffff, 0x7f00, 1)),
            ipv6((0, 0, 0, 0, 0, 0, 0x7f00, 1)),
            IpSocketAddress::Ipv4(Ipv4SocketAddress {
                port: 80,
                address: (127, 0, 0, 1),
            }),
        ]
        .map(|addr| to_socket_addr(&addr, IpAddressFamily::Ipv6).is_some());
        assert_eq!(
            taken,
            [true, true, true, false, false, false],
            "an IPv6 socket must take ::1, ::, and 2001:db8::1, and refuse ::ffff:127.0.0.1, \
             ::127.0.0.1, and an IPv4 address, as wasmtime-wasi's address family check does"
        );
    }

    // @behavior NW-228
    #[test]
    fn a_lookup_failure_answers_the_code_its_eai_kind_names() {
        assert_eq!(
            [LookupError::NoName, LookupError::Again, LookupError::Fail].map(ErrorCode::from),
            [
                ErrorCode::NameUnresolvable,
                ErrorCode::TemporaryResolverFailure,
                ErrorCode::PermanentResolverFailure,
            ],
            "a lookup failing as EAI_NONAME, EAI_AGAIN, and EAI_FAIL must answer \
             name-unresolvable, temporary-resolver-failure, and permanent-resolver-failure"
        );
    }

    // @behavior NW-074
    #[test]
    fn a_host_failure_answers_the_code_wasmtime_wasi_gives_it() {
        assert_eq!(
            [
                Errno::BrokenPipe,
                Errno::AddressInUse,
                Errno::ConnectionReset,
                Errno::NetworkDown,
                Errno::HostDown,
                Errno::MachineNotOnNetwork,
                Errno::NoBufferSpace,
                Errno::DestinationAddressRequired,
                Errno::ProtocolNotAvailable,
                Errno::TooManyOpenFiles,
                Errno::TooManyOpenFilesInSystem,
                Errno::MessageTooLong,
                Errno::WouldBlock,
                Errno::InvalidInput,
            ]
            .map(|err| ErrorCode::from(&err)),
            [
                ErrorCode::Unknown,
                ErrorCode::AddressInUse,
                ErrorCode::ConnectionReset,
                ErrorCode::RemoteUnreachable,
                ErrorCode::RemoteUnreachable,
                ErrorCode::RemoteUnreachable,
                ErrorCode::OutOfMemory,
                ErrorCode::InvalidState,
                ErrorCode::NotSupported,
                ErrorCode::NewSocketLimit,
                ErrorCode::NewSocketLimit,
                ErrorCode::DatagramTooLarge,
                ErrorCode::WouldBlock,
                ErrorCode::InvalidArgument,
            ],
            "EPIPE, EADDRINUSE, ECONNRESET, ENETDOWN, EHOSTDOWN, ENONET, ENOBUFS, EDESTADDRREQ, \
             ENOPROTOOPT, EMFILE, ENFILE, EMSGSIZE, EAGAIN, and EINVAL must answer unknown, \
             address-in-use, connection-reset, remote-unreachable three times, out-of-memory, \
             invalid-state, not-supported, \
             new-socket-limit twice, datagram-too-large, would-block, and invalid-argument, as \
             wasmtime-wasi maps them"
        );
    }
}
