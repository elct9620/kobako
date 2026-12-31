//! A socket is a file, as Linux's `net/socket.c` makes one: every socket
//! stands on sockfs, and its file hands each call to the protocol's operations,
//! as `socket_file_ops` hands them to `proto_ops`.

use std::borrow::Cow;
use std::collections::HashSet;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr};
use std::ops::ControlFlow;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use socket2::{SockRef, Socket};

use crate::Errno;
use crate::cred::Cred;
use crate::vfs::{
    Dentry, FMode, File, FileOperations, FileSystemType, FileType, Inode, InodeOperations, Kiocb,
    Kstat, OpenHow, PollMask, SuperBlock, VfsMount, alloc_file_pseudo,
};
use crate::wait::PollTable;

use super::connections::{ConnectionBudget, ConnectionCharge, OpenConnections, try_charge};
use super::namespace::TcpSockets;
use super::trace::trace_deny_access;
use super::{Namespace, Stack, TcpSock, UdpSock};
use crate::egress::{Connection, DenyReason, Protocol, Ruleset};

/// How much a socket holds each way before it stops reading and refuses
/// more, as `sk_rcvbuf` and `sk_sndbuf` bound a Linux socket and net core's
/// `rmem_max` and `wmem_max` bound what either may be set to, so a full
/// buffer pushes back on the peer.
pub const MAX_SOCKET_BUFFER: usize = 64 * 1024;

/// What one protocol answers for its socket, as Linux's `struct proto_ops`:
/// its bind, the file's reads and writes, what a poll finds, its shutdown,
/// names, and options, and the release once every view is gone, whichever
/// protocol stands behind.
pub trait ProtoOps: Send + Sync {
    /// Take `addr` as the socket's own end once the socket hooks passed it,
    /// its port from `net`'s ports for the protocol, as `->bind` runs after
    /// `__sys_bind` asks `security_socket_bind`: an IPv6 address answers
    /// `AddressFamilyNotSupported`, a socket bound or connected already
    /// `InvalidInput`, and a port held elsewhere `AddressInUse`, as
    /// `__inet_bind` refuses one.
    fn bind(&self, net: &Namespace, addr: SocketAddr) -> Result<(), Errno>;
    /// Connect to `addr`, the address the guest named, once the socket hooks
    /// passed it, as `->connect` runs after `__sys_connect` asks
    /// `security_socket_connect`: the socket's own state is checked first,
    /// then `net` translates `addr` as cgroup `connect4` does and its ruleset
    /// judges the real destination. The connection is charged to
    /// `open_connections` and spends one of `budget`.
    fn connect(
        &self,
        net: &Namespace,
        addr: SocketAddr,
        open_connections: &Arc<OpenConnections>,
        budget: &ConnectionBudget,
    ) -> Result<(), Errno>;
    /// Read what the socket holds and who sent it, as `->recvmsg` fills
    /// `msg_name`: a datagram's peer as the guest named it, none for a
    /// stream; `WouldBlock` while it holds nothing yet.
    fn recvmsg(&self, buf: &mut [u8]) -> Result<(usize, Option<SocketAddr>), Errno>;
    /// Hand `recv_actor` each datagram held, whole and with the peer that sent
    /// it, until it breaks, as `->read_skb` hands its actor the skb it
    /// dequeued rather than copying it out; with none it answers as `recvmsg`
    /// does. The socket stays locked throughout, so a failure that comes
    /// meanwhile waits for the next call, as `do_recvmmsg` leaves it in
    /// `sk_err`, and the actor may not call the socket. A protocol with none
    /// answers `EOPNOTSUPP`, as a socket whose `read_skb` is unset does.
    fn read_skb(
        &self,
        _recv_actor: &mut dyn FnMut(Vec<u8>, SocketAddr) -> ControlFlow<()>,
    ) -> Result<(), Errno> {
        Err(Errno::Unsupported)
    }
    /// Write what the socket takes now; `WouldBlock` while it takes nothing.
    fn sendmsg(&self, buf: &[u8]) -> Result<usize, Errno>;
    /// What a call would find ready, the socket's wait queue registered on
    /// `table`, as a protocol's `->poll` calls `sock_poll_wait`.
    fn poll(&self, table: Option<&mut PollTable>) -> PollMask;
    /// Shut the reading side, the writing side, or both down, as
    /// `inet_shutdown` marks `sk_shutdown`; a socket connected to nothing
    /// answers `ENOTCONN`.
    fn shutdown(&self, how: Shutdown) -> Result<(), Errno>;
    /// The `peer` end, or the guest's own, as `->getname` answers each. The
    /// peer is the address the guest named, mapped back from the real one
    /// through cgroup `getpeername4`; a socket connected to nothing answers
    /// `ENOTCONN`. The own end passes cgroup `getsockname4`: the guest's own
    /// virtual address and the port its namespace gave as the connect began,
    /// or the unspecified address before then, as Linux answers an unbound
    /// socket.
    fn getname(&self, peer: bool) -> Result<SocketAddr, Errno>;
    /// The protocol the socket speaks, as `sk_protocol` names it, which the
    /// socket hooks judge a connect by.
    fn protocol(&self) -> Protocol;
    /// The value `opt` holds on this socket, never the host's; one the
    /// protocol has not answers `ProtocolNotAvailable`.
    fn getsockopt(&self, opt: SockOpt) -> Result<u32, Errno>;
    /// Set `opt` to `value`, as `setsockopt` does, refusing what Linux
    /// refuses; a host socket already dialed takes it at once.
    fn setsockopt(&self, opt: SockOpt, value: u32) -> Result<(), Errno>;
    /// Close the socket once every view is gone, as `sock_close` runs on the
    /// last `fput`; a protocol may finish sending before its host socket goes.
    fn release(&self);
}

/// A socket option a protocol may answer, as `setsockopt`'s level and name
/// pick one. Sizes are bytes, times are seconds, and a flag is 0 or 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SockOpt {
    /// `SO_RCVBUF`, which reads twice what was set.
    RcvBuf,
    /// `SO_SNDBUF`, which reads twice what was set.
    SndBuf,
    /// `IP_TTL`.
    Ttl,
    /// `SO_KEEPALIVE`.
    KeepAlive,
    /// `TCP_KEEPIDLE`.
    KeepIdle,
    /// `TCP_KEEPINTVL`.
    KeepIntvl,
    /// `TCP_KEEPCNT`.
    KeepCnt,
    /// `TCP_NODELAY`, which sends each write without Nagle's delay.
    NoDelay,
}

/// The bottom of the virtual range, `198.18.0.0/15`, inside the reserved set,
/// so no real destination is ever in it.
pub(crate) const VIRTUAL_BASE: u32 = u32::from_be_bytes([198, 18, 0, 0]);

/// How many virtual addresses the range holds.
pub(crate) const VIRTUAL_SIZE: u32 = 1 << 17;

/// The guest's own end of every socket it connects, `198.19.255.254`, kept
/// out of what a lookup hands out, as a container in its own network
/// namespace reads its veth's address while the host translates. It sits
/// below the virtual range's last address, the one a broadcast would take.
pub(crate) const LOCAL_ADDRESS: Ipv4Addr = Ipv4Addr::from_bits(VIRTUAL_BASE + VIRTUAL_SIZE - 2);

/// The ports a bind to port 0 or a connect gives the guest for its own end,
/// Linux's default `ip_local_port_range`, taken in turn from the bottom and
/// around again, so no host port reaches the guest and a script reads the
/// same ports each run.
const VIRTUAL_PORTS: std::ops::RangeInclusive<u16> = 32768..=60999;

/// The ports one protocol's sockets hold in a namespace, as TCP's `bhash`
/// and UDP's `udp_table` keep each bound port: a port is held by one socket
/// at a time, and goes back as that socket puts it.
pub(crate) struct BindHash {
    ports: Mutex<Ports>,
}

/// The ports in use, and where the next search for a free one starts.
struct Ports {
    in_use: HashSet<u16>,
    next: u16,
}

impl BindHash {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            ports: Mutex::new(Ports {
                in_use: HashSet::new(),
                next: *VIRTUAL_PORTS.start(),
            }),
        })
    }

    fn ports(&self) -> MutexGuard<'_, Ports> {
        self.ports.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `port` held for one socket, or `EADDRINUSE` while another holds it,
    /// as `inet_csk_get_port` and `udp_lib_get_port` find it taken.
    fn get_port(self: &Arc<Self>, port: u16) -> Result<BoundPort, Errno> {
        if self.ports().in_use.insert(port) {
            Ok(BoundPort {
                hash: self.clone(),
                port,
            })
        } else {
            Err(Errno::AddressInUse)
        }
    }

    /// The first free port of `VIRTUAL_PORTS` from where the last search
    /// left off, as `inet_csk_find_open_port`, `inet_hash_connect`, and
    /// `udp_lib_get_port` search `ip_local_port_range` past each port held;
    /// `None` once every one is held.
    fn find_open_port(self: &Arc<Self>) -> Option<BoundPort> {
        let mut ports = self.ports();
        let start = ports.next;
        let mut port = start;
        loop {
            let after = if port == *VIRTUAL_PORTS.end() {
                *VIRTUAL_PORTS.start()
            } else {
                port + 1
            };
            if ports.in_use.insert(port) {
                ports.next = after;
                return Some(BoundPort {
                    hash: self.clone(),
                    port,
                });
            }
            if after == start {
                return None;
            }
            port = after;
        }
    }
}

/// One port a socket holds in its protocol's `BindHash`, given back as it is
/// dropped, as `__inet_put_port` takes a socket off its bucket.
pub(crate) struct BoundPort {
    hash: Arc<BindHash>,
    port: u16,
}

impl Drop for BoundPort {
    fn drop(&mut self) {
        self.hash.ports().in_use.remove(&self.port);
    }
}

/// Where a socket stands as the calls TCP and UDP share read Linux's
/// `sk_state`: a UDP socket naming a peer is `TCP_ESTABLISHED`, as
/// `__ip4_datagram_connect` sets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SkState {
    /// `TCP_CLOSE`: connected to nothing, or back from a failure.
    Close,
    /// `TCP_SYN_SENT`: a connect under way.
    SynSent,
    /// `TCP_ESTABLISHED`.
    Established,
}

/// What every inet socket holds beside its protocol's own state, as Linux's
/// `inet_sock` sits beneath `tcp_sock` and `udp_sock`.
pub(crate) struct InetSock {
    /// The port the socket holds, as `inet_num`, which a bind or a connect
    /// takes and closing puts back.
    num: Option<BoundPort>,
    /// The port the guest reads for its own end, as `inet_sport`, kept after
    /// the port goes back until another is taken.
    sport: Option<u16>,
    /// The address a bind named, as `inet_rcv_saddr`.
    rcv_saddr: Ipv4Addr,
    /// The peer as the guest named it, a virtual address standing for its
    /// name, as cgroup `getpeername4` maps a real peer back.
    pub(crate) peer: Option<SocketAddr>,
    /// How much each queue holds, as `sk_rcvbuf` and `sk_sndbuf`.
    pub(crate) buffers: Buffers,
    /// The hop limit sent with, as `inet_sock` keeps `uc_ttl`.
    pub(crate) uc_ttl: u8,
    /// The socket's pending failure, as `sk_err`: answered once, then
    /// cleared, as `sock_error` swaps it with zero.
    pub(crate) err: Option<Errno>,
    /// The guest shut its reading side down, as `sk_shutdown`'s
    /// `RCV_SHUTDOWN`.
    pub(crate) rcv_shutdown: bool,
    /// The guest shut its writing side down, as `SEND_SHUTDOWN`.
    pub(crate) send_shutdown: bool,
    /// The socket's charge to its Sandbox's cap and the process's, given
    /// back as it is released; an upstream socket shares its request's.
    pub(crate) charge: Option<Arc<ConnectionCharge>>,
    /// Whether the bind named its port, which the socket then keeps once it
    /// closes, as `SOCK_BINDPORT_LOCK` does.
    bindport_locked: bool,
}

impl InetSock {
    /// A socket whose queues start at `buffers`.
    pub(crate) fn new(buffers: Buffers) -> Self {
        Self {
            num: None,
            sport: None,
            rcv_saddr: Ipv4Addr::UNSPECIFIED,
            peer: None,
            buffers,
            uc_ttl: IPDEFTTL,
            err: None,
            rcv_shutdown: false,
            send_shutdown: false,
            charge: None,
            bindport_locked: false,
        }
    }

    /// Take `addr` as the socket's own end, its port from `hash`, as
    /// `__inet_bind` does: an IPv6 address answers `EAFNOSUPPORT`, and a
    /// socket holding a port, or past `TCP_CLOSE` and so bound by its connect,
    /// `EINVAL`. Port 0 takes a free virtual port, and a named port one no
    /// other socket holds, either answering `EADDRINUSE` once none is left,
    /// as the protocol's `get_port` does.
    pub(crate) fn bind(
        &mut self,
        addr: SocketAddr,
        state: SkState,
        hash: &Arc<BindHash>,
    ) -> Result<(), Errno> {
        let IpAddr::V4(ip) = addr.ip() else {
            return Err(Errno::AddressFamilyNotSupported);
        };
        if self.num.is_some() || state != SkState::Close {
            return Err(Errno::InvalidInput);
        }
        let num = match addr.port() {
            0 => hash.find_open_port().ok_or(Errno::AddressInUse)?,
            port => hash.get_port(port)?,
        };
        self.sport = Some(num.port);
        self.num = Some(num);
        self.bindport_locked = addr.port() != 0;
        self.rcv_saddr = ip;
        Ok(())
    }

    /// Give back the port the socket holds once it closes, unless a bind
    /// named it, as `tcp_set_state` puts the port on entering `TCP_CLOSE`
    /// without `SOCK_BINDPORT_LOCK`.
    pub(crate) fn put_port(&mut self) {
        if !self.bindport_locked {
            self.num = None;
        }
    }

    /// The peer as the guest named it, or the guest's own end, as
    /// `inet_getname` answers TCP and UDP alike. A peer answers `ENOTCONN`
    /// unless one is named and the socket is past `TCP_SYN_SENT`. The own end
    /// reads `inet_rcv_saddr`, or the guest's own virtual address once it
    /// names a peer, and `inet_sport`.
    pub(crate) fn getname(&self, peer: bool, state: SkState) -> Result<SocketAddr, Errno> {
        if peer {
            return match state {
                SkState::Established => self.peer.ok_or(Errno::NotConnected),
                SkState::Close | SkState::SynSent => Err(Errno::NotConnected),
            };
        }
        let ip = match (self.rcv_saddr.is_unspecified(), self.peer) {
            (true, Some(_)) => LOCAL_ADDRESS,
            _ => self.rcv_saddr,
        };
        Ok(SocketAddr::from((ip, self.sport.unwrap_or(0))))
    }

    /// Hold a free port from `hash` as a connect begins, unless the socket
    /// holds one, as `inet_hash_connect` picks a port only when `inet_num` is
    /// zero, answering `EADDRNOTAVAIL` once none is left. A port put back once
    /// the socket closed is then replaced, while reading the socket's own end
    /// still answers the old one until then, as `inet_sport` keeps it.
    pub(crate) fn hash_connect(&mut self, hash: &Arc<BindHash>) -> Result<(), Errno> {
        if self.num.is_none() {
            let num = hash.find_open_port().ok_or(Errno::AddressNotAvailable)?;
            self.sport = Some(num.port);
            self.num = Some(num);
        }
        Ok(())
    }

    /// A new charge to `open_connections` and the process, or `None`
    /// when the socket holds one already, so a socket connecting again
    /// counts once; either cap full answers `EAGAIN`.
    pub(crate) fn charge_connection(
        &self,
        open_connections: &Arc<OpenConnections>,
    ) -> Result<Option<Arc<ConnectionCharge>>, Errno> {
        match self.charge {
            Some(_) => Ok(None),
            None => try_charge(open_connections)
                .map(|charge| Some(Arc::new(charge)))
                .ok_or(Errno::WouldBlock),
        }
    }

    /// Mark the sides `how` names shut, as `inet_shutdown` sets
    /// `sk_shutdown`.
    pub(crate) fn mark_shutdown(&mut self, how: Shutdown) {
        self.rcv_shutdown |= matches!(how, Shutdown::Read | Shutdown::Both);
        self.send_shutdown |= matches!(how, Shutdown::Write | Shutdown::Both);
    }

    /// Shut the sides `how` names, as `inet_shutdown` does for TCP and UDP
    /// alike: a socket in `TCP_CLOSE` marks them still and answers
    /// `ENOTCONN`. A protocol disconnects one in `TCP_SYN_SENT` itself.
    pub(crate) fn shutdown(&mut self, how: Shutdown, state: SkState) -> Result<(), Errno> {
        self.mark_shutdown(how);
        match state {
            SkState::Close => Err(Errno::NotConnected),
            SkState::SynSent | SkState::Established => Ok(()),
        }
    }

    /// Give back the socket's charge, as `sk_free` does once the socket is
    /// released.
    pub(crate) fn release(&mut self) {
        self.charge = None;
    }

    /// What `opt` reads at the socket and IP levels, as `sk_getsockopt` and
    /// `do_ip_getsockopt` answer; a TCP option answers `ProtocolNotAvailable`.
    pub(crate) fn getsockopt(&self, opt: SockOpt) -> Result<u32, Errno> {
        let value = match opt {
            SockOpt::RcvBuf => self.buffers.rcvbuf,
            SockOpt::SndBuf => self.buffers.sndbuf,
            SockOpt::Ttl => usize::from(self.uc_ttl),
            _ => return Err(Errno::ProtocolNotAvailable),
        };
        Ok(u32::try_from(value).unwrap_or(u32::MAX))
    }

    /// Set `opt` at the socket and IP levels, as `sk_setsockopt` and
    /// `do_ip_setsockopt` do for every inet protocol: a buffer to twice
    /// `value`, and the hop limit, which reaches `host`, a host socket
    /// already dialed, at once; a host refusing it leaves the old value, as a
    /// failed `setsockopt` changes nothing. A TCP option answers
    /// `ProtocolNotAvailable`.
    pub(crate) fn setsockopt(
        &mut self,
        opt: SockOpt,
        value: u32,
        host: Option<SockRef<'_>>,
    ) -> Result<(), Errno> {
        let bytes = usize::try_from(value).unwrap_or(usize::MAX);
        match opt {
            SockOpt::RcvBuf => self.buffers.set_rcvbuf(bytes),
            SockOpt::SndBuf => self.buffers.set_sndbuf(bytes),
            SockOpt::Ttl => {
                let ttl = to_ttl(value)?;
                if let Some(host) = host {
                    set_hop_limit(&host, ttl).map_err(|err| Errno::from_io_error(&err))?;
                }
                self.uc_ttl = ttl;
            }
            _ => return Err(Errno::ProtocolNotAvailable),
        }
        Ok(())
    }
}

/// The least `SO_RCVBUF` and `SO_SNDBUF` leave a queue, Linux's
/// `SOCK_MIN_RCVBUF` and `SOCK_MIN_SNDBUF`.
const SOCK_MIN_RCVBUF: usize = 2304;
const SOCK_MIN_SNDBUF: usize = 4608;

/// What a TCP socket's queues hold until it connects, Linux's `tcp_wmem[1]`
/// and `tcp_rmem[1]`.
const TCP_WMEM_DEFAULT: usize = 16 * 1024;
const TCP_RMEM_DEFAULT: usize = 128 * 1024;

/// How much a socket's queues hold, as `sk_rcvbuf` and `sk_sndbuf`. Each
/// starts at Linux's default and never passes `MAX_SOCKET_BUFFER`, which
/// plays `rmem_max` and `wmem_max` as twice the most a set takes.
pub(crate) struct Buffers {
    pub(crate) rcvbuf: usize,
    pub(crate) sndbuf: usize,
    /// Whether the guest set `SO_SNDBUF`, which Linux's `SOCK_SNDBUF_LOCK`
    /// keeps from growing.
    sndbuf_locked: bool,
}

impl Default for Buffers {
    /// A datagram socket's, Linux's `rmem_default` and `wmem_default`, both
    /// past the cap.
    fn default() -> Self {
        Self::new(MAX_SOCKET_BUFFER, MAX_SOCKET_BUFFER)
    }
}

impl Buffers {
    /// A TCP socket's, until it connects.
    pub(crate) fn tcp() -> Self {
        Self::new(TCP_RMEM_DEFAULT, TCP_WMEM_DEFAULT)
    }

    /// Ones of `rcvbuf` and `sndbuf` bytes, each held to the cap.
    fn new(rcvbuf: usize, sndbuf: usize) -> Self {
        Self {
            rcvbuf: rcvbuf.min(MAX_SOCKET_BUFFER),
            sndbuf: sndbuf.min(MAX_SOCKET_BUFFER),
            sndbuf_locked: false,
        }
    }

    /// Grow a connected TCP socket's send buffer, as `tcp_sndbuf_expand` makes
    /// room for its window: two of `TCP_INIT_CWND` segments, which pass the
    /// cap at any MSS. One the guest set stays.
    pub(crate) fn sndbuf_expand(&mut self) {
        if !self.sndbuf_locked {
            self.sndbuf = MAX_SOCKET_BUFFER;
        }
    }

    /// Twice `bytes`, within the cap, as `sock_setsockopt` doubles a value to
    /// leave room for its bookkeeping.
    fn to_buffer_room(bytes: usize, least: usize) -> usize {
        (bytes.min(MAX_SOCKET_BUFFER / 2) * 2).max(least)
    }

    pub(crate) fn set_rcvbuf(&mut self, bytes: usize) {
        self.rcvbuf = Self::to_buffer_room(bytes, SOCK_MIN_RCVBUF);
    }

    pub(crate) fn set_sndbuf(&mut self, bytes: usize) {
        self.sndbuf = Self::to_buffer_room(bytes, SOCK_MIN_SNDBUF);
        self.sndbuf_locked = true;
    }
}

/// The hop limit a socket sends with until the guest sets one, Linux's
/// `IPDEFTTL`; the host's own default never reaches the guest.
pub(crate) const IPDEFTTL: u8 = 64;

/// `ttl` as a hop limit Linux takes, 1 to 255, refusing the rest with EINVAL
/// as `do_ip_setsockopt` does.
pub(crate) fn to_ttl(ttl: u32) -> Result<u8, Errno> {
    match u8::try_from(ttl) {
        Ok(0) | Err(_) => Err(Errno::InvalidInput),
        Ok(ttl) => Ok(ttl),
    }
}

/// Give the host socket `socket` the hop limit `ttl`, as `IP_TTL` on an IPv4
/// one and `IPV6_UNICAST_HOPS` on an IPv6 one, since the guest's IPv4 socket
/// may reach the host over IPv6 and each family keeps its own.
pub(crate) fn set_hop_limit(socket: &Socket, ttl: u8) -> io::Result<()> {
    if socket.local_addr()?.is_ipv6() {
        socket.set_unicast_hops_v6(ttl.into())
    } else {
        socket.set_ttl_v4(ttl.into())
    }
}

/// `value` within 1 to `max`, else EINVAL, as Linux bounds a TCP option.
pub(crate) fn ensure_within(value: u32, max: u32) -> Result<(), Errno> {
    if (1..=max).contains(&value) {
        Ok(())
    } else {
        Err(Errno::InvalidInput)
    }
}

/// Take how a non-blocking connect on `stream` stands: `None` while it is
/// under way, and its outcome once it settled. Every dialer of a host stream
/// reads it the same way.
pub(crate) fn take_connect_outcome(stream: &mio::net::TcpStream) -> Option<io::Result<()>> {
    connect_outcome(stream.peer_addr(), || stream.take_error())
}

/// A connect's outcome from the peer's name, then `SO_ERROR` only once the
/// name says it is not connected. A kernel records why a connect failed
/// before it marks the socket disconnected, so a name read first never sees
/// a failure whose reason is not pending yet; read the other way round, a
/// refusal landing between the two reads answers BSD's `EINVAL` from
/// `getpeername` in place of the refusal itself.
fn connect_outcome(
    peer: io::Result<SocketAddr>,
    take_error: impl FnOnce() -> io::Result<Option<io::Error>>,
) -> Option<io::Result<()>> {
    let Err(peer_error) = peer else {
        return Some(Ok(()));
    };
    match take_error() {
        Ok(Some(err)) | Err(err) => Some(Err(err)),
        Ok(None) if peer_error.kind() == io::ErrorKind::NotConnected => None,
        Ok(None) => Some(Err(peer_error)),
    }
}

/// The one Filesystem every socket stands on, as Linux's `sock_mnt`. No path
/// reaches it: a socket is only ever open.
static SOCK_MNT: LazyLock<Arc<VfsMount>> = LazyLock::new(|| {
    let sb = SuperBlock::new(SockFs).expect("sockfs fills in nothing that can fail");
    VfsMount::kern_mount(sb)
});

/// A socket reports what it is and no length, as `sock_alloc` makes one.
struct SockFs;

impl FileSystemType for SockFs {
    fn fill_super(self: Arc<Self>, sb: &mut SuperBlock) -> Result<(), Errno> {
        sb.d_make_root(Inode::new(&Kstat::new(FileType::Dir, 0), self));
        Ok(())
    }
}

impl InodeOperations for SockFs {
    fn getattr(&self, _dentry: &Dentry) -> Result<Kstat, Errno> {
        Ok(Kstat::new(FileType::Sock, 0))
    }
}

/// What answers for a socket file, as `socket_file_ops` hands each call to the
/// socket's protocol operations. The file never waits: a read or write that
/// would wait answers EAGAIN and the guest polls, since WASI's sockets never
/// block.
struct SocketFile {
    ops: Arc<dyn ProtoOps>,
}

impl FileOperations for SocketFile {
    /// A read of nothing answers zero before the socket is asked, as
    /// `sock_read_iter` does, so it takes no datagram.
    fn read_iter(&mut self, _iocb: &mut Kiocb, buf: &mut [u8]) -> Result<usize, Errno> {
        if buf.is_empty() {
            return Ok(0);
        }
        self.ops.recvmsg(buf).map(|(n, _)| n)
    }

    fn write_iter(&mut self, _iocb: &mut Kiocb, buf: &[u8]) -> Result<usize, Errno> {
        self.ops.sendmsg(buf)
    }

    fn poll(&self, _mode: FMode, table: Option<&mut PollTable>) -> PollMask {
        self.ops.poll(table)
    }

    fn is_stream(&self) -> bool {
        true
    }
}

impl Drop for SocketFile {
    fn drop(&mut self) {
        self.ops.release();
    }
}

/// The socket file of `sock`, opened as `cred` for reading and writing, as
/// Linux's `sock_alloc_file` makes one; dropping it releases the socket.
pub fn sock_alloc_file(sock: Arc<dyn ProtoOps>, cred: &Arc<Cred>) -> File {
    let inode = Inode::new(&Kstat::new(FileType::Sock, 0), Arc::new(SockFs));
    alloc_file_pseudo(
        inode,
        &SOCK_MNT,
        &OpenHow {
            read: true,
            write: true,
            ..OpenHow::default()
        },
        Box::new(SocketFile { ops: sock }),
        cred,
    )
}

/// The address family a socket is made in, as `socket()`'s `domain`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AddressFamily {
    /// `AF_INET`.
    Inet,
    /// `AF_INET6`, which the guest has none of.
    Inet6,
}

impl AddressFamily {
    /// The family `ip` is an address of, as an address's `sa_family` names it.
    pub(crate) fn of(ip: IpAddr) -> Self {
        match ip {
            IpAddr::V4(_) => Self::Inet,
            IpAddr::V6(_) => Self::Inet6,
        }
    }
}

/// Refuse a family the guest has no socket of, as `__sock_create` answers
/// `EAFNOSUPPORT` for a family no `net_proto_family` registered; an address of
/// such a family reaches no socket, so a connect to one answers the same.
pub(crate) fn check_family(family: AddressFamily) -> Result<(), Errno> {
    match family {
        AddressFamily::Inet => Ok(()),
        AddressFamily::Inet6 => Err(Errno::AddressFamilyNotSupported),
    }
}

impl TcpSock {
    /// A TCP socket of `family`, connected to nothing, in `net`, as
    /// `__sock_create` makes one; it connects through `net`'s network stack.
    pub fn create(net: &Namespace, family: AddressFamily) -> Result<Arc<Self>, Errno> {
        check_family(family)?;
        Ok(Self::create_kern(net.stack(), net.tcp_sockets()))
    }

    /// A TCP socket the runtime makes for itself, as `sock_create_kern` does:
    /// it connects through `stack`, and `sockets` holds it until the
    /// Invocation ends.
    pub(crate) fn create_kern(stack: &Arc<dyn Stack>, sockets: &TcpSockets) -> Arc<Self> {
        let sock = Self::new(stack.clone());
        sockets.hold(&sock);
        sock
    }
}

impl UdpSock {
    /// A UDP socket of `family`, connected to nothing, in `net`, as
    /// `__sock_create` makes one.
    pub fn create(_net: &Namespace, family: AddressFamily) -> Result<Arc<Self>, Errno> {
        check_family(family)?;
        Ok(Self::new())
    }
}

/// Bind `sock` to `addr` in `net` as `cred`, as `__sys_bind` asks
/// `security_socket_bind` before the protocol's `->bind`; the host socket
/// takes its own address as it connects.
pub fn sys_bind(
    net: &Namespace,
    cred: &Cred,
    sock: &dyn ProtoOps,
    addr: SocketAddr,
) -> Result<(), Errno> {
    cred.security_socket_bind(addr)?;
    sock.bind(net, addr)
}

/// Connect `sock` in `net` to `addr`, the address the guest named, as `cred`,
/// as `__sys_connect` does: the socket hooks judge what the guest named
/// first, then the socket's `->connect` takes it. `None` stands for
/// `AF_UNSPEC`, which Linux takes as a disconnect; a socket naming no peer
/// would send each datagram anywhere, so it is refused. The connection counts
/// against `open_connections` and `budget`.
pub fn sys_connect(
    net: &Namespace,
    cred: &Cred,
    sock: &dyn ProtoOps,
    addr: Option<SocketAddr>,
    open_connections: &Arc<OpenConnections>,
    budget: &ConnectionBudget,
) -> Result<(), Errno> {
    let addr = addr.ok_or(Errno::PermissionDenied)?;
    security_socket_connect(net, cred, addr, sock.protocol())?;
    sock.connect(net, addr, open_connections, budget)
}

/// Judge a `protocol` connection to `addr` through the socket hooks `cred`
/// holds, the name a virtual address in `net` stands for in place of the
/// address, as `security_socket_connect` runs before the protocol's
/// `connect`.
fn security_socket_connect(
    net: &Namespace,
    cred: &Cred,
    addr: SocketAddr,
    protocol: Protocol,
) -> Result<(), Errno> {
    let host = match net.translation_of(addr) {
        Some(Some((name, _))) => name,
        _ => addr.ip().to_string(),
    };
    cred.security_socket_connect(&Connection::new(&host, addr.port(), protocol))
        .inspect_err(|_| {
            let service = Some((addr.port(), protocol));
            trace_deny_access(DenyReason::Policy, &host, service);
        })
}

/// Where a socket's connect leads once cgroup `connect4` ran: the literal
/// address the guest named, or the name a virtual address stands for, the
/// real address it stands for, and the port.
pub(crate) enum Destination {
    Literal(SocketAddr),
    Named {
        name: String,
        real: IpAddr,
        port: u16,
    },
}

impl Destination {
    /// The host and port the guest asked for, a virtual address read as the
    /// name it stands for.
    fn service(&self) -> (Cow<'_, str>, u16) {
        match self {
            Self::Literal(addr) => (addr.ip().to_string().into(), addr.port()),
            Self::Named { name, port, .. } => (name.into(), *port),
        }
    }
}

/// What a socket's connect to `addr` reaches in `net` once its state check
/// passed, as cgroup `connect4` runs inside the protocol's `connect`: an IPv6
/// address answers `EAFNOSUPPORT`, as `tcp_v4_connect` and
/// `__ip4_datagram_connect` refuse one; a
/// virtual address turns into the name it stands for and the one real
/// address it stands for, one no name holds answering `EACCES`, which a
/// recorded run keeps as a refusal over `protocol`; any other stands as
/// itself.
pub(crate) fn connect4(
    net: &Namespace,
    addr: SocketAddr,
    protocol: Protocol,
) -> Result<Destination, Errno> {
    check_family(AddressFamily::of(addr.ip()))?;
    match net.translation_of(addr) {
        None => Ok(Destination::Literal(addr)),
        Some(None) => {
            let service = Some((addr.port(), protocol));
            trace_deny_access(DenyReason::Endpoint, &addr.ip().to_string(), service);
            Err(Errno::PermissionDenied)
        }
        Some(Some((name, real))) => Ok(Destination::Named {
            name,
            real,
            port: addr.port(),
        }),
    }
}

/// The real address a `protocol` connection to `dest` dials, once `net`'s
/// ruleset lets it, as the filter judges what leaves after the socket took
/// its port; `EACCES` when it does not, which a recorded run keeps as a
/// refusal.
pub(crate) fn filter(
    net: &Namespace,
    dest: &Destination,
    protocol: Protocol,
) -> Result<SocketAddr, Errno> {
    filter_with(net.ruleset(), &**net.stack(), dest, protocol).map_err(|reason| {
        let (host, port) = dest.service();
        trace_deny_access(reason, &host, Some((port, protocol)));
        Errno::PermissionDenied
    })
}

/// The real address a `protocol` connection to `dest` dials once `ruleset`
/// lets it, judged against the host's own addresses as `stack` reads them;
/// why it does not otherwise.
pub(crate) fn filter_with(
    ruleset: &Ruleset,
    stack: &dyn Stack,
    dest: &Destination,
    protocol: Protocol,
) -> Result<SocketAddr, DenyReason> {
    match dest {
        Destination::Literal(addr) => ruleset
            .admit_literal(*addr, protocol)
            .map(|()| *addr)
            .map_err(|_| DenyReason::Endpoint),
        Destination::Named { name, real, port } => {
            if !ruleset.admits_service(name, *port, protocol) {
                return Err(DenyReason::Endpoint);
            }
            admitted_addresses_of(stack, ruleset, name, &[*real], *port, protocol)
                .pop()
                .ok_or(DenyReason::Address)
        }
    }
}

/// The addresses `real`, resolved from `name`, the ruleset admits to `port`
/// over `protocol`, judged against the host's own addresses as `stack` reads
/// them. A host whose addresses cannot be read admits none, so an unreadable
/// interface list refuses a connect rather than judging as if the host had
/// none. Every path that dials a name passes through here.
fn admitted_addresses_of(
    stack: &dyn Stack,
    ruleset: &Ruleset,
    name: &str,
    real: &[IpAddr],
    port: u16,
    protocol: Protocol,
) -> Vec<SocketAddr> {
    match stack.interface_addrs() {
        Ok(local) => ruleset.admitted_addresses_of(name, real, port, protocol, &local),
        Err(_) => Vec::new(),
    }
}

/// What the socket tests share.
#[cfg(test)]
pub(crate) mod testing {
    use crate::sched::testing::within_max_wait;
    use crate::vfs::PollMask;
    use crate::wait::{PollTable, do_poll};

    /// Wait on `poll`, a socket's or its file's, until it finds `mask`; past
    /// the longest a test waits, the test fails.
    pub(crate) fn wait_for(poll: impl Fn(Option<&mut PollTable>) -> PollMask, mask: PollMask) {
        let found =
            within_max_wait(|| do_poll(|| None, |table| poll(table).contains(mask).then_some(())));
        assert_eq!(found, Ok(Some(())), "the socket's poll must find {mask:?}");
    }

    /// How many times a wait on `poll` to read woke over `quiet`, and whether
    /// it found something: each wake asks `poll` again, so a wait nothing
    /// woke asks it once as it starts and once as it ends.
    pub(crate) fn looks_waiting_to_read(
        poll: impl Fn(Option<&mut PollTable>) -> PollMask,
        quiet: std::time::Duration,
    ) -> (usize, bool) {
        let end = std::time::Instant::now() + quiet;
        let mut looks = 0;
        let found = within_max_wait(|| {
            do_poll(
                || Some(end),
                |table| {
                    looks += 1;
                    poll(table).contains(PollMask::IN).then_some(())
                },
            )
        });
        (looks, found == Ok(Some(())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A refusal can land between the two reads; BSD then answers EINVAL from
    // getpeername while ECONNREFUSED is still pending in SO_ERROR.
    // @behavior RT-345
    #[test]
    fn a_refusal_between_the_reads_still_answers_econnrefused() {
        let refused = || io::Error::from(io::ErrorKind::ConnectionRefused);
        let kinds = [
            connect_outcome(Err(io::Error::from(io::ErrorKind::InvalidInput)), || {
                Ok(Some(refused()))
            }),
            connect_outcome(Err(io::Error::from(io::ErrorKind::NotConnected)), || {
                Ok(Some(refused()))
            }),
            connect_outcome(Err(io::Error::from(io::ErrorKind::NotConnected)), || {
                Ok(None)
            }),
            connect_outcome(Ok(SocketAddr::from(([127, 0, 0, 1], 80))), || {
                panic!("a connected socket's pending error is left for its next read")
            }),
        ]
        .map(|outcome| outcome.map(|settled| settled.map_err(|err| err.kind())));
        assert_eq!(
            kinds,
            [
                Some(Err(io::ErrorKind::ConnectionRefused)),
                Some(Err(io::ErrorKind::ConnectionRefused)),
                None,
                Some(Ok(())),
            ],
            "a non-blocking connect's outcome must read the pending failure whenever the peer has \
             no name, so a refusal answers ECONNREFUSED whether getpeername answers EINVAL, as \
             BSD does once refused, or ENOTCONN, as Linux does; with no failure pending, ENOTCONN \
             is a connect still under way"
        );
    }

    // @behavior NW-066
    #[test]
    fn a_socket_of_an_ipv6_family_answers_eafnosupport() {
        let egress =
            crate::egress::Egress::new("api", Arc::new(crate::egress::Builder::default())).unwrap();
        let net = crate::net::testing::Invocation::for_egress(
            &egress,
            Arc::new(super::super::stack::testing::CountsDials::default()),
            Arc::new(super::super::HyperOutbound::through(
                &super::super::HostInet,
            )),
        );
        let answers = (
            TcpSock::create(&net, AddressFamily::Inet6).err(),
            UdpSock::create(&net, AddressFamily::Inet6).err(),
            TcpSock::create(&net, AddressFamily::Inet).is_ok(),
        );
        assert_eq!(
            answers,
            (
                Some(Errno::AddressFamilyNotSupported),
                Some(Errno::AddressFamilyNotSupported),
                true
            ),
            "a TCP or UDP socket asked for in the IPv6 family must answer EAFNOSUPPORT, as the \
             guest carries IPv4 alone, while one in the IPv4 family is made"
        );
    }
}
