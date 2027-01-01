//! A UDP socket the guest holds, connected to one peer, as Linux's `udp_sock`
//! behind a socket file. The host socket is non-blocking and the reactor
//! watches it: each change reads what arrived into the receive queue, then
//! wakes the socket's wait queue. A send goes to the host socket at once, as
//! `udp_sendmsg` sends, and a read takes one datagram, as `recv` on a
//! datagram socket does.

use std::collections::VecDeque;
use std::io;
use std::net::{Shutdown, SocketAddr};
use std::ops::ControlFlow;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use super::connections::{ConnectionBudget, OpenConnections};
use super::namespace::Namespace;
use super::stack::Stack;
use crate::egress::Protocol;
use crate::reactor::{Reactor, Ready, Registration};
use socket2::SockRef;

use super::socket::{
    BindHash, Buffers, InetSock, ProtoOps, SkState, SockOpt, connect4, filter, set_hop_limit,
};
use crate::Errno;
use crate::vfs::PollMask;
use crate::wait::{PollTable, WaitQueueHead, poll_wait};

/// The most one IPv4 datagram carries.
pub const MAX_DATAGRAM: usize = 65_507;

/// What the receive queue spends on a datagram beside its bytes, as Linux's
/// `skb->truesize` counts the `sk_buff` itself, so even empty datagrams fill
/// `rcvbuf`.
const DATAGRAM_OVERHEAD: usize = std::mem::size_of::<(Vec<u8>, SocketAddr)>();

/// The most datagrams one pump takes from the host socket, as
/// `NAPI_POLL_WEIGHT` bounds one poll, so a flooded socket holds neither the
/// reactor nor a guest call.
const MAX_PUMPED_DATAGRAMS: usize = 64;

/// What a queued datagram of `len` bytes spends of `rcvbuf`.
fn truesize_of(len: usize) -> usize {
    len + DATAGRAM_OVERHEAD
}

struct State {
    /// The host socket, and its place in the reactor, until released.
    host: Option<(mio::net::UdpSocket, Registration)>,
    /// The datagrams that arrived and the guest has not read, each with the
    /// peer it came from as the guest named it, as `sk_receive_queue` keeps
    /// each skb's source, and the bytes they hold.
    receive_queue: VecDeque<(Vec<u8>, SocketAddr)>,
    rmem_alloc: usize,
    /// Whether the host socket took the last send, until the reactor next
    /// sees it change, as `sock_writeable` reads its room.
    writable: bool,
    /// What every inet socket holds. A send goes to the host at once, so
    /// `SO_SNDBUF` only reads back; once the reading side is shut, an empty
    /// queue still answers EAGAIN, as `__skb_recv_udp` does, and once the
    /// writing side is, a send answers `EPIPE`.
    inet: InetSock,
}

impl State {
    /// The `sk_state` it stands in: established once it names a peer.
    fn sk_state(&self) -> SkState {
        match self.inet.peer {
            Some(_) => SkState::Established,
            None => SkState::Close,
        }
    }

    /// The pending failure, else the next datagram, as `__skb_recv_udp` asks
    /// `sock_error` before the queue.
    fn dequeue(&mut self) -> Result<(Vec<u8>, SocketAddr), Errno> {
        if let Some(err) = self.inet.err.take() {
            return Err(err);
        }
        let (datagram, from) = self.receive_queue.pop_front().ok_or(Errno::WouldBlock)?;
        self.rmem_alloc -= truesize_of(datagram.len());
        Ok((datagram, from))
    }
}

/// Connect `socket` to `target` from a source address chosen anew, as WASI's
/// `stream` disconnects before it connects. Linux alone keeps the earlier one
/// across a second connect, and gives an ephemeral port up as it disconnects,
/// so that port is bound again.
fn repoint(socket: &mio::net::UdpSocket, target: SocketAddr) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        let port = socket.local_addr()?.port();
        rustix::net::connect_unspec(socket)?;
        if socket.local_addr()?.port() == 0 {
            let local = SocketAddr::new(super::resolv::any_address_of(target).ip(), port);
            SockRef::from(socket).bind(&local.into())?;
        }
    }
    socket.connect(target)
}

/// One UDP socket, shared by the socket file and the reactor.
pub struct UdpSock {
    state: Mutex<State>,
    wait: Arc<WaitQueueHead>,
    this: Weak<Self>,
}

impl UdpSock {
    /// A socket connected to nothing, as `inet_create` makes one; its queue
    /// holds what its receive buffer allows.
    pub(crate) fn new() -> Arc<Self> {
        Arc::new_cyclic(|this| Self {
            state: Mutex::new(State {
                host: None,
                receive_queue: VecDeque::new(),
                rmem_alloc: 0,
                writable: true,
                inet: InetSock::new(Buffers::default()),
            }),
            wait: Arc::default(),
            this: this.clone(),
        })
    }

    /// Point the host socket at `addr` through `stack`, the guest having
    /// named `peer`, the host socket watched by the reactor; it counts against
    /// `open_connections` and the process until released, and each dial
    /// spends one of `budget` before it reaches the stack; a full count or a
    /// spent budget answers `EAGAIN`. Connecting again moves the peer and
    /// keeps the charge, and the host socket and its port where that socket
    /// can reach `addr`, as `__ip4_datagram_connect` repoints a socket.
    pub(crate) fn dial(
        &self,
        stack: &Arc<dyn Stack>,
        addr: SocketAddr,
        peer: SocketAddr,
        open_connections: &Arc<OpenConnections>,
        budget: &ConnectionBudget,
    ) -> Result<(), Errno> {
        let charge = self.state().inet.charge_connection(open_connections)?;
        budget.spend()?;
        {
            let mut state = self.state();
            // The host socket repoints within its family, where the stack
            // routes `addr` to, or a fresh one is made.
            let target = match state.host.as_ref() {
                Some((socket, _)) => {
                    let local = socket
                        .local_addr()
                        .map_err(|err| Errno::from_io_error(&err))?;
                    stack
                        .route_connect(local, addr)
                        .map_err(|err| Errno::from_io_error(&err))?
                }
                None => None,
            };
            if let Some(target) = target {
                // What the old peer sent reads as its own, so it is taken in
                // before the host socket repoints.
                self.pump(&mut state);
                // A host socket that cannot move gives way to a fresh one,
                // whose own failure is the guest's to read.
                let repointed = match state.host.as_ref() {
                    Some((socket, _)) => repoint(socket, target).is_ok(),
                    None => false,
                };
                state.inet.peer = repointed.then_some(peer);
                if repointed {
                    state.writable = true;
                    return Ok(());
                }
            }
        }
        let reactor = Reactor::current().map_err(|err| Errno::from_io_error(&err))?;
        let host = stack
            .datagram_connect(addr)
            .map_err(|err| Errno::from_io_error(&err))?;
        // The guest's own setsockopt already took the hop limit, so a host
        // socket refusing it as it dials is no part of the connect's
        // outcome, as a TCP dial leaves it out.
        let _ = set_hop_limit(&SockRef::from(&host), self.state().inet.uc_ttl);
        let mut socket = mio::net::UdpSocket::from_std(host);
        let ready: Weak<dyn Ready> = self.this.clone();
        let registration = reactor
            .register(&mut socket, ready, false)
            .map_err(|err| Errno::from_io_error(&err))?;
        let mut state = self.state();
        // What the old peer sent reads as its own, so it is taken in before
        // the host socket it waits in goes.
        self.pump(&mut state);
        if let Some((mut earlier, registration)) = state.host.take() {
            registration.deregister(&mut earlier);
        }
        state.host = Some((socket, registration));
        state.inet.peer = Some(peer);
        state.writable = true;
        if let Some(charge) = charge {
            state.inet.charge = Some(charge);
        }
        Ok(())
    }

    /// Hold a free port from `ports` as the guest's own, unless one is held,
    /// as `inet_autobind` binds a socket holding none.
    pub(crate) fn autobind(&self, ports: &Arc<BindHash>) -> Result<(), Errno> {
        self.state().inet.hash_connect(ports)
    }

    /// How many datagrams arrived that the guest has not read, as Linux's
    /// `skb_queue_len` reads a socket's receive queue.
    pub fn receive_queue_len(&self) -> usize {
        self.state().receive_queue.len()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Read what arrived, without blocking and at most `MAX_PUMPED_DATAGRAMS`
    /// at once, each labelled with the peer the guest named; one an earlier
    /// peer sent as the socket repointed is dropped, as a datagram may be
    /// lost. A full receive queue drops what comes, as a full `sk_rcvbuf`
    /// does. A failure the host reports is kept pending and the queue reads
    /// on behind it, as datagrams queue behind `sk_err`. A turn that spends
    /// its bound asks the reactor to take another, as NAPI repolls, since no
    /// further event may come for what already waits.
    fn pump(&self, state: &mut State) {
        let Some((socket, registration)) = state.host.as_ref() else {
            return;
        };
        let host_peer = socket.peer_addr().ok();
        let peer = state.inet.peer;
        let mut datagram = vec![0; MAX_DATAGRAM];
        let mut count = 0;
        while count < MAX_PUMPED_DATAGRAMS {
            match socket.recv_from(&mut datagram) {
                Ok((n, from)) => {
                    count += 1;
                    let Some(peer) = peer.filter(|_| host_peer == Some(from)) else {
                        continue;
                    };
                    // A full buffer drops it, but an empty queue takes one
                    // past the buffer, as `__udp_enqueue_schedule_skb` does.
                    let truesize = state.rmem_alloc + truesize_of(n);
                    let room = truesize <= state.inet.buffers.rcvbuf;
                    if room || state.rmem_alloc == 0 {
                        state
                            .receive_queue
                            .push_back((datagram[..n].to_vec(), peer));
                        state.rmem_alloc += truesize_of(n);
                    }
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                Err(err) => {
                    count += 1;
                    state.inet.err = Some(to_udp_error(&err));
                }
            }
        }
        if count == MAX_PUMPED_DATAGRAMS {
            let ready: Weak<dyn Ready> = self.this.clone();
            registration.repoll(ready);
        }
    }

    fn pump_and_wake(&self, mut state: MutexGuard<'_, State>) {
        self.pump(&mut state);
        drop(state);
        self.wait.wake_up();
    }
}

impl Ready for UdpSock {
    /// What arrived reads into the queue, and the host socket may take a send
    /// again, so the reactor stops watching for room.
    fn on_event(&self, _events: PollMask) {
        let mut state = self.state();
        state.writable = true;
        if let Some((socket, registration)) = state.host.as_mut() {
            registration.set_nospace(socket, false);
        }
        self.pump_and_wake(state);
    }

    /// Fail with `ECONNABORTED` and forget the peer, as `udp_abort` sets
    /// `sk_err` and disconnects; the host socket goes, so a later connect
    /// dials afresh.
    fn abort(&self) {
        let mut state = self.state();
        state.inet.err = Some(Errno::ConnectionAborted);
        state.inet.peer = None;
        if let Some((mut socket, registration)) = state.host.take() {
            registration.deregister(&mut socket);
        }
        drop(state);
        self.wait.wake_up();
    }
}

/// UDP's answers for its socket file, as `inet_dgram_ops` hands each call to
/// `udp_prot`.
impl ProtoOps for UdpSock {
    /// `net`'s `connect4`, then within the connection caps a port, the
    /// ruleset, and the host socket pointed at the real address it admits, as
    /// `inet_dgram_connect` runs `connect4` and then autobinds a socket
    /// holding no port, answering `EAGAIN` once none is free. UDP opens no
    /// handshake, so that address is its peer; the port stays held whatever
    /// the connect answers, as an autobind does.
    fn connect(
        &self,
        net: &Namespace,
        addr: SocketAddr,
        open_connections: &Arc<OpenConnections>,
        budget: &ConnectionBudget,
    ) -> Result<(), Errno> {
        let dest = connect4(net, addr, Protocol::Udp)?;
        self.autobind(net.ports_of(Protocol::Udp))
            .map_err(|_| Errno::WouldBlock)?;
        let real = filter(net, &dest, Protocol::Udp)?;
        self.dial(net.stack(), real, addr, open_connections, budget)
    }

    /// A socket connected to a peer holds its own end already, as
    /// `inet_dgram_connect` autobinds one through `inet_autobind`.
    fn bind(&self, net: &Namespace, addr: SocketAddr) -> Result<(), Errno> {
        let mut state = self.state();
        let sk_state = state.sk_state();
        state.inet.bind(addr, sk_state, net.ports_of(Protocol::Udp))
    }

    /// One datagram, cut to `buf`, and the peer it came from as the guest
    /// named it, as `udp_recvmsg` fills `msg_name` with each one's source. A
    /// pending failure is answered first, once, and then cleared, as
    /// `__skb_recv_udp` asks `sock_error` before it dequeues, so the socket
    /// reads on. An empty queue answers `WouldBlock` even once its reading
    /// side is shut, as a non-blocking `__skb_recv_udp` answers EAGAIN and
    /// only a blocking wait ends on `RCV_SHUTDOWN`. A read takes only what the
    /// queue holds, as `__skb_recv_udp` reads the socket's own queue; what a
    /// bounded turn left in the host socket comes with the reactor's next.
    fn recvmsg(&self, buf: &mut [u8]) -> Result<(usize, Option<SocketAddr>), Errno> {
        let (datagram, from) = self.state().dequeue()?;
        let n = buf.len().min(datagram.len());
        buf[..n].copy_from_slice(&datagram[..n]);
        Ok((n, Some(from)))
    }

    /// Each datagram `recvmsg` would cut to its buffer, whole, as
    /// `udp_read_skb` dequeues through `skb_recv_udp`, the same step
    /// `udp_recvmsg` takes.
    fn read_skb(
        &self,
        recv_actor: &mut dyn FnMut(Vec<u8>, SocketAddr) -> ControlFlow<()>,
    ) -> Result<(), Errno> {
        let mut state = self.state();
        let mut next = state.dequeue()?;
        while recv_actor(next.0, next.1).is_continue() {
            // Only an empty queue ends it here, the failure taken already.
            let Ok(datagram) = state.dequeue() else {
                break;
            };
            next = datagram;
        }
        Ok(())
    }

    /// One datagram, sent whole and at once, as `udp_sendmsg` sends: one past
    /// what UDP carries answers EMSGSIZE, one with no peer to go to
    /// EDESTADDRREQ, and a pending failure is answered once first. Once its
    /// writing side is shut a send answers EPIPE, as `sock_alloc_send_pskb`
    /// refuses on `SEND_SHUTDOWN`. A host socket with no room answers
    /// `WouldBlock` and sends nothing, so no datagram is taken that a release
    /// could lose.
    fn sendmsg(&self, buf: &[u8]) -> Result<usize, Errno> {
        if buf.len() > MAX_DATAGRAM {
            return Err(Errno::MessageTooLong);
        }
        let mut state = self.state();
        if let Some(err) = state.inet.err.take() {
            return Err(err);
        }
        if state.inet.peer.is_none() {
            return Err(Errno::DestinationAddressRequired);
        }
        if state.inet.send_shutdown {
            return Err(Errno::BrokenPipe);
        }
        let Some((socket, registration)) = state.host.as_mut() else {
            return Err(Errno::WouldBlock);
        };
        let outcome = loop {
            match socket.send(buf) {
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                outcome => break outcome,
            }
        };
        match outcome {
            Ok(_) => Ok(buf.len()),
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                registration.set_nospace(socket, true);
                state.writable = false;
                Err(Errno::WouldBlock)
            }
            Err(err) => Err(to_udp_error(&err)),
        }
    }

    /// As `datagram_poll` answers: readable once a datagram waits or its
    /// reading side is shut, writable while the host socket takes a send,
    /// hung up once both sides are shut, and failed while a failure is
    /// pending.
    fn poll(&self, table: Option<&mut PollTable>) -> PollMask {
        poll_wait(&self.wait, table);
        let state = self.state();
        let mut mask = PollMask::default();
        if !state.receive_queue.is_empty() || state.inet.rcv_shutdown {
            mask = mask | PollMask::IN;
        }
        if (state.host.is_some() && state.writable) || state.inet.peer.is_none() {
            mask = mask | PollMask::OUT;
        }
        if state.inet.rcv_shutdown && state.inet.send_shutdown {
            mask = mask | PollMask::HUP;
        }
        if state.inet.err.is_some() {
            mask = mask | PollMask::ERR;
        }
        mask
    }

    /// Mark the sides `how` names shut, as `inet_shutdown` does; a socket
    /// connected to no peer marks them and answers `ENOTCONN`.
    fn shutdown(&self, how: Shutdown) -> Result<(), Errno> {
        let mut state = self.state();
        let sk_state = state.sk_state();
        let shut = state.inet.shutdown(how, sk_state);
        drop(state);
        self.wait.wake_up();
        shut
    }

    fn protocol(&self) -> Protocol {
        Protocol::Udp
    }

    fn getname(&self, peer: bool) -> Result<SocketAddr, Errno> {
        let state = self.state();
        state.inet.getname(peer, state.sk_state())
    }

    /// The buffers and the hop limit; UDP has no TCP option.
    fn getsockopt(&self, opt: SockOpt) -> Result<u32, Errno> {
        self.state().inet.getsockopt(opt)
    }

    /// A buffer past it drops a datagram, as a full `sk_rcvbuf` does; a send
    /// goes to the host at once, so `SO_SNDBUF` only reads back. A hop limit
    /// reaches a host socket already there at once.
    fn setsockopt(&self, opt: SockOpt, value: u32) -> Result<(), Errno> {
        let mut guard = self.state();
        let state = &mut *guard;
        let host = state.host.as_ref().map(|(socket, _)| SockRef::from(socket));
        state.inet.setsockopt(opt, value, host)
    }

    /// Let the host socket go, deregistered from the reactor.
    fn release(&self) {
        let mut state = self.state();
        state.inet.release();
        state.receive_queue.clear();
        state.rmem_alloc = 0;
        if let Some((mut socket, registration)) = state.host.take() {
            registration.deregister(&mut socket);
        }
        drop(state);
        self.wait.wake_up();
    }
}

/// A host failure as Linux's UDP answers it. Windows reports an ICMP port
/// unreachable as `WSAECONNRESET`, where Linux's `udp_err` sets
/// `ECONNREFUSED`, and a datagram socket has no connection to reset.
fn to_udp_error(err: &io::Error) -> Errno {
    match Errno::from_io_error(err) {
        Errno::ConnectionReset => Errno::ConnectionRefused,
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use std::net::UdpSocket;

    use super::*;
    use std::time::{Duration, Instant};

    use crate::net::MAX_SOCKET_BUFFER;
    use crate::net::socket::testing::wait_for;
    use crate::net::{HostInet, IpProtocol};

    /// A socket connected to `addr` through the host.
    fn connected_socket(addr: SocketAddr) -> Arc<UdpSock> {
        let sock = UdpSock::new();
        let stack: Arc<dyn Stack> = Arc::new(HostInet);
        sock.dial(
            &stack,
            addr,
            addr,
            &OpenConnections::new(None),
            &ConnectionBudget::new(None),
        )
        .expect("an uncapped socket connects");
        sock
    }

    /// A socket connected to a peer that has sent it one datagram.
    fn readable_socket() -> (Arc<UdpSock>, UdpSocket) {
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let sock = connected_socket(peer.local_addr().unwrap());
        let host = sock
            .state()
            .host
            .as_ref()
            .map(|(socket, _)| socket.local_addr());
        peer.send_to(b"hello", host.unwrap().unwrap()).unwrap();
        wait_for(|table| sock.poll(table), PollMask::IN);
        (sock, peer)
    }

    // @behavior NW-257
    #[test]
    fn a_quiet_udp_socket_leaves_its_waiter_asleep() {
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let sock = connected_socket(peer.local_addr().unwrap());
        let result = crate::net::socket::testing::looks_waiting_to_read(
            |table| sock.poll(table),
            Duration::from_millis(200),
        );
        assert_eq!(
            result,
            (2, false),
            "a guest waiting to read a UDP socket whose peer sends nothing must look once as its \
             wait starts and once as it ends, woken by nothing in between; (looks, found) was \
             {result:?}"
        );
    }

    // @behavior NW-125
    #[test]
    fn a_udp_socket_holds_its_hop_limit_and_receive_buffer() {
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = peer.local_addr().unwrap();
        let sock = UdpSock::new();
        let get = |opt| sock.getsockopt(opt).unwrap() as usize;
        let defaults = (
            get(SockOpt::Ttl),
            get(SockOpt::RcvBuf),
            get(SockOpt::SndBuf),
        );
        let zero = sock.setsockopt(SockOpt::Ttl, 0);
        sock.setsockopt(SockOpt::Ttl, 9)
            .expect("a hop limit Linux takes");
        sock.setsockopt(SockOpt::RcvBuf, 1000).unwrap();
        sock.setsockopt(SockOpt::SndBuf, 1000).unwrap();
        let stack: Arc<dyn Stack> = Arc::new(HostInet);
        sock.dial(
            &stack,
            addr,
            addr,
            &OpenConnections::new(None),
            &ConnectionBudget::new(None),
        )
        .expect("an uncapped socket connects");
        let host = sock
            .state()
            .host
            .as_ref()
            .map(|(socket, _)| (socket.ttl().unwrap(), socket.local_addr().unwrap()));
        let (host_ttl, local) = host.expect("the socket holds its host socket");
        send_witnessed(&peer, local, [[1; 1000]; 4]);
        drain_host_socket(&sock);
        let queue_len = sock.state().receive_queue.len();
        assert_eq!(
            (
                defaults,
                zero,
                host_ttl,
                get(SockOpt::RcvBuf),
                get(SockOpt::SndBuf),
                queue_len
            ),
            (
                (64, MAX_SOCKET_BUFFER, MAX_SOCKET_BUFFER),
                Err(Errno::InvalidInput),
                9,
                2304,
                4608,
                2
            ),
            "a UDP socket must read Linux's default hop limit, refuse zero with EINVAL, give the \
             host socket it connects the limit set, and drop datagrams past a receive buffer \
             doubled as Linux doubles it"
        );
    }

    // @behavior NW-148
    #[test]
    fn empty_datagrams_fill_the_receive_buffer_too() {
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = peer.local_addr().unwrap();
        let sock = UdpSock::new();
        sock.setsockopt(SockOpt::RcvBuf, 1000).unwrap();
        let stack: Arc<dyn Stack> = Arc::new(HostInet);
        sock.dial(
            &stack,
            addr,
            addr,
            &OpenConnections::new(None),
            &ConnectionBudget::new(None),
        )
        .expect("an uncapped socket connects");
        let local = sock
            .state()
            .host
            .as_ref()
            .map(|(socket, _)| socket.local_addr().unwrap())
            .expect("the socket holds its host socket");
        send_witnessed(&peer, local, [[0u8; 0]; 200]);
        drain_host_socket(&sock);
        assert_eq!(
            sock.state().receive_queue.len(),
            41,
            "a UDP socket whose receive buffer reads 2304 must queue no more than 41 of 200 \
             empty datagrams, as each spends the queue entry that holds it and its sender, as \
             Linux's truesize counts the sk_buff"
        );
    }

    // @behavior NW-185
    #[test]
    fn an_empty_queue_takes_a_datagram_past_the_receive_buffer() {
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = peer.local_addr().unwrap();
        let sock = UdpSock::new();
        sock.setsockopt(SockOpt::RcvBuf, 1000).unwrap();
        let stack: Arc<dyn Stack> = Arc::new(HostInet);
        sock.dial(
            &stack,
            addr,
            addr,
            &OpenConnections::new(None),
            &ConnectionBudget::new(None),
        )
        .expect("an uncapped socket connects");
        let local = sock
            .state()
            .host
            .as_ref()
            .map(|(socket, _)| socket.local_addr().unwrap())
            .expect("the socket holds its host socket");
        send_witnessed(&peer, local, [[7; 3000]; 2]);
        drain_host_socket(&sock);
        let lengths = sock
            .state()
            .receive_queue
            .iter()
            .map(|(bytes, _)| bytes.len())
            .collect::<Vec<_>>();
        assert_eq!(
            lengths,
            [3000],
            "a UDP socket whose receive buffer reads 2304 must take one 3000-byte datagram into \
             its empty queue and drop the next, as __udp_enqueue_schedule_skb accepts a packet \
             past rcvbuf only while the queue is empty"
        );
    }

    // @behavior NW-152
    #[test]
    fn a_udp_shutdown_keeps_reads_nonblocking_and_refuses_sends_as_linux() {
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let sock = connected_socket(peer.local_addr().unwrap());
        let unconnected_sock = UdpSock::new();
        let before = sock.recvmsg(&mut [0; 4]);
        sock.shutdown(Shutdown::Read)
            .expect("a connected socket shuts down");
        let read = (
            sock.recvmsg(&mut [0; 4]),
            sock.poll(None).contains(PollMask::IN),
        );
        sock.shutdown(Shutdown::Write)
            .expect("a connected socket shuts down");
        let result = sock.sendmsg(b"late");
        assert_eq!(
            (
                before,
                read,
                result,
                sock.poll(None).contains(PollMask::HUP),
                unconnected_sock.shutdown(Shutdown::Both)
            ),
            (
                Err(Errno::WouldBlock),
                (Err(Errno::WouldBlock), true),
                Err(Errno::BrokenPipe),
                true,
                Err(Errno::NotConnected)
            ),
            "a non-blocking UDP socket whose reading side is shut must poll readable yet still \
             answer EAGAIN on an empty queue, answer EPIPE to a send once its writing side is \
             shut, poll hung up once both are, and answer ENOTCONN to a shutdown with no peer, \
             as Linux's inet_shutdown and __skb_recv_udp"
        );
    }

    // @behavior NW-086
    #[test]
    fn a_zero_byte_read_keeps_the_datagram() {
        let (sock, _peer) = readable_socket();
        let mut file = crate::net::sock_alloc_file(sock, &Arc::default());
        let mut buf = [0; 8];
        let zero = file.read(&mut []);
        let next = file.read(&mut buf).map(|n| buf[..n].to_vec());
        assert_eq!(
            (zero, next),
            (Ok(0), Ok(b"hello".to_vec())),
            "File::read of zero bytes from a UDP socket holding a datagram must answer zero and \
             leave the datagram for the next read"
        );
    }

    // @behavior NW-087
    #[test]
    fn a_failure_answers_before_the_datagram_it_holds() {
        let (sock, _peer) = readable_socket();
        sock.state().inet.err = Some(Errno::ConnectionRefused);
        let mask = sock.poll(None);
        let mut buf = [0; 8];
        let first = sock.recvmsg(&mut buf);
        let second = sock.recvmsg(&mut buf).map(|(n, _)| buf[..n].to_vec());
        assert_eq!(
            (mask, first, second),
            (
                PollMask::IN | PollMask::OUT | PollMask::ERR,
                Err(Errno::ConnectionRefused),
                Ok(b"hello".to_vec())
            ),
            "a UDP socket holding a datagram and a failure must poll IN and ERR, then answer the \
             failure before the datagram, as __skb_recv_udp asks sock_error first"
        );
    }

    /// Stop the reactor taking `sock`'s datagrams in, so each stays in the
    /// host's queue until the socket itself takes it; the host socket's own
    /// address.
    fn stop_reactor_for(sock: &UdpSock) -> SocketAddr {
        let round = Arc::new(TellsOnEvent::default());
        let (tx, rx) = std::sync::mpsc::channel();
        *round.0.lock().unwrap() = Some(tx);
        let round: Arc<dyn Ready> = round;
        let local = {
            let mut state = sock.state();
            let (socket, registration) = state.host.as_mut().expect("a connected socket");
            registration.deregister(socket);
            // An event the reactor took before the deregister may still run,
            // but only within the round that ends before this one runs.
            registration.repoll(Arc::downgrade(&round));
            socket.local_addr().unwrap()
        };
        rx.recv_timeout(crate::sched::testing::MAX_WAIT)
            .expect("the reactor never ran a round past the deregister");
        local
    }

    /// Tells once of the first change the reactor hands it.
    #[derive(Default)]
    struct TellsOnEvent(Mutex<Option<std::sync::mpsc::Sender<()>>>);

    impl Ready for TellsOnEvent {
        fn on_event(&self, _events: PollMask) {
            if let Some(tx) = self.0.lock().unwrap().take() {
                let _ = tx.send(());
            }
        }

        fn abort(&self) {}
    }

    /// Send `count` one-byte datagrams numbered from 0 from `peer` to
    /// `local`, all waiting in the host socket's queue once it returns.
    fn send_numbered(peer: &UdpSocket, local: SocketAddr, count: u8) {
        send_witnessed(peer, local, (0..count).map(|i| [i]));
    }

    /// Send each of `datagrams` from `peer` to `local`, then one to a witness
    /// socket, and wait until the witness hears it: loopback hands one
    /// sender's datagrams over in order, so every datagram before it waits in
    /// the host socket's queue by then.
    fn send_witnessed(
        peer: &UdpSocket,
        local: SocketAddr,
        datagrams: impl IntoIterator<Item = impl AsRef<[u8]>>,
    ) {
        let witness = UdpSocket::bind("127.0.0.1:0").unwrap();
        witness
            .set_read_timeout(Some(crate::sched::testing::MAX_WAIT))
            .unwrap();
        for datagram in datagrams {
            peer.send_to(datagram.as_ref(), local).unwrap();
        }
        peer.send_to(b"w", witness.local_addr().unwrap()).unwrap();
        witness
            .recv_from(&mut [0; 1])
            .expect("the datagram sent after the others never reached its witness");
    }

    /// Hand `sock` its events until its host socket holds nothing, so each
    /// datagram that waited there was queued or dropped.
    fn drain_host_socket(sock: &UdpSock) {
        let start = Instant::now();
        while start.elapsed() < crate::sched::testing::MAX_WAIT {
            sock.on_event(PollMask::IN);
            let state = sock.state();
            let (socket, _) = state.host.as_ref().expect("a connected socket");
            match socket.peek_from(&mut [0; 8]) {
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => return,
                _ => {}
            }
        }
        panic!(
            "the host socket still held datagrams past the longest a test waits, so the socket's \
             events never take what arrived"
        );
    }

    /// Wait until a datagram waits in `sock`'s host socket.
    fn wait_until_queued(sock: &UdpSock) {
        crate::sched::testing::wait_until("the peer's datagram reaching the host socket", || {
            let state = sock.state();
            let (socket, _) = state.host.as_ref().expect("a connected socket");
            socket.peek_from(&mut [0; 8]).is_ok()
        });
    }

    // @behavior NW-174
    #[test]
    fn a_flooded_udp_socket_takes_its_datagrams_in_bounded_turns() {
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let sock = connected_socket(peer.local_addr().unwrap());
        let local = stop_reactor_for(&sock);
        send_numbered(&peer, local, 100);
        // The turn is read under its own lock, before a repoll can take more.
        let one_turn = {
            let mut state = sock.state();
            sock.pump(&mut state);
            state.receive_queue.len()
        };
        let rest_taken = crate::sched::testing::holds_within_max_wait(|| {
            sock.state().receive_queue.len() == 100
        });
        let mut read = Vec::new();
        let mut buf = [0; 1];
        while let Ok((1, _)) = sock.recvmsg(&mut buf) {
            read.push(buf[0]);
        }
        assert_eq!(
            (one_turn, rest_taken, read),
            (64, true, (0..100u8).collect::<Vec<_>>()),
            "a UDP socket whose peer sent 100 datagrams must take 64 in one turn, as \
             NAPI_POLL_WEIGHT bounds one poll, and read all 100 in order once a later turn takes \
             the rest"
        );
    }

    // @behavior NW-174
    #[test]
    fn a_turn_that_spends_its_bound_is_taken_again_unread() {
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let sock = connected_socket(peer.local_addr().unwrap());
        let local = stop_reactor_for(&sock);
        send_numbered(&peer, local, 100);
        sock.pump(&mut sock.state());
        assert!(
            crate::sched::testing::holds_within_max_wait(|| {
                sock.state().receive_queue.len() == 100
            }),
            "a UDP socket whose turn took 64 of 100 datagrams must take the rest in a later turn \
             with no read and no further event, as NAPI repolls a device that spent its weight"
        );
    }

    #[test]
    fn a_datagram_read_whole_is_handed_over_from_the_queue() {
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let sock = connected_socket(peer.local_addr().unwrap());
        let local = stop_reactor_for(&sock);
        peer.send_to(b"whole", local).unwrap();
        wait_until_queued(&sock);
        sock.pump(&mut sock.state());
        let ptr = sock.state().receive_queue[0].0.as_ptr();
        let mut read = None;
        sock.read_skb(&mut |datagram, from| {
            read = Some((datagram.as_ptr(), datagram, from));
            ControlFlow::Break(())
        })
        .unwrap();
        assert_eq!(
            (read, sock.state().rmem_alloc),
            (
                Some((ptr, b"whole".to_vec(), peer.local_addr().unwrap())),
                0
            ),
            "a UDP datagram through read_skb must be the one its queue held, handed over with \
             its peer and its share of the receive buffer released, as udp_read_skb dequeues it"
        );
    }

    // The failure comes from another thread once the first datagram is handed
    // over, so it waits on the socket or lands between the two.
    // @behavior NW-314
    #[test]
    fn a_failure_that_comes_amid_a_batch_answers_the_next_read() {
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let sock = connected_socket(peer.local_addr().unwrap());
        let local = stop_reactor_for(&sock);
        send_numbered(&peer, local, 2);
        assert!(
            crate::sched::testing::holds_within_max_wait(|| {
                let mut state = sock.state();
                sock.pump(&mut state);
                state.receive_queue.len() == 2
            }),
            "the two datagrams must reach the socket's queue"
        );
        let mut read = 0;
        let mut aborter = None;
        let batch = sock.read_skb(&mut |_, _| {
            read += 1;
            aborter.get_or_insert_with(|| {
                let sock = sock.clone();
                std::thread::spawn(move || sock.abort())
            });
            ControlFlow::Continue(())
        });
        aborter
            .expect("a datagram was read")
            .join()
            .expect("the abort returns");
        let next = [sock.recvmsg(&mut [0; 4]), sock.recvmsg(&mut [0; 4])];
        assert_eq!(
            (batch, read, next),
            (
                Ok(()),
                2,
                [Err(Errno::ConnectionAborted), Err(Errno::WouldBlock)]
            ),
            "a failure that reaches a UDP socket while its datagrams are read as a batch must \
             leave the batch whole and answer the next read once, as do_recvmmsg keeps it in sk_err"
        );
    }

    // @behavior NW-172
    #[test]
    fn a_datagram_reads_with_the_peer_that_sent_it() {
        let first = UdpSocket::bind("127.0.0.1:0").unwrap();
        let second = UdpSocket::bind("127.0.0.1:0").unwrap();
        let (at_first, at_second) = (first.local_addr().unwrap(), second.local_addr().unwrap());
        let sock = connected_socket(at_first);
        let local = stop_reactor_for(&sock);
        first.send_to(b"one", local).unwrap();
        wait_until_queued(&sock);
        let stack: Arc<dyn Stack> = Arc::new(HostInet);
        sock.dial(
            &stack,
            at_second,
            at_second,
            &OpenConnections::new(None),
            &ConnectionBudget::new(None),
        )
        .expect("an uncapped socket connects again");
        second.send_to(b"two", local).unwrap();
        wait_until_queued(&sock);
        sock.pump(&mut sock.state());
        let mut buf = [0; 8];
        let mut read = || {
            sock.recvmsg(&mut buf)
                .map(|(n, from)| (buf[..n].to_vec(), from))
        };
        assert_eq!(
            (read(), read()),
            (
                Ok((b"one".to_vec(), Some(at_first))),
                Ok((b"two".to_vec(), Some(at_second)))
            ),
            "a UDP socket's read after it connects to a second peer must read the first \
             peer's datagram with the first peer and the second's with the second, as \
             udp_recvmsg names each datagram's source"
        );
    }

    // @behavior NW-172
    #[test]
    fn a_datagram_waiting_as_the_socket_moves_family_reads_with_its_peer() {
        let first = UdpSocket::bind("127.0.0.1:0").unwrap();
        let second = UdpSocket::bind("[::1]:0").unwrap();
        let (at_first, at_second) = (first.local_addr().unwrap(), second.local_addr().unwrap());
        let sock = connected_socket(at_first);
        let local = stop_reactor_for(&sock);
        first.send_to(b"one", local).unwrap();
        wait_until_queued(&sock);
        let stack: Arc<dyn Stack> = Arc::new(HostInet);
        sock.dial(
            &stack,
            at_second,
            at_second,
            &OpenConnections::new(None),
            &ConnectionBudget::new(None),
        )
        .expect("an uncapped socket connects to an IPv6 peer");
        let mut buf = [0; 8];
        let read = sock
            .recvmsg(&mut buf)
            .map(|(n, from)| (buf[..n].to_vec(), from));
        assert_eq!(
            read,
            Ok((b"one".to_vec(), Some(at_first))),
            "a UDP socket that connects from an IPv4 peer to an IPv6 one must still read the \
             datagram the first peer sent before, with the first peer, as Linux's repointed \
             socket keeps its receive queue"
        );
    }

    // @behavior NW-227
    #[test]
    fn a_socket_connected_again_repoints_within_the_family_its_route_sends_in() {
        let first = UdpSocket::bind("127.0.0.1:0").unwrap();
        let second = UdpSocket::bind("[::1]:0").unwrap();
        let (to_first, to_second) = (
            SocketAddr::from(([93, 184, 216, 34], 53)),
            SocketAddr::from(([93, 184, 216, 35], 53)),
        );
        let mock = Arc::new(crate::net::Mock::default());
        mock.route(IpProtocol::Udp, to_first, first.local_addr().unwrap());
        mock.route(IpProtocol::Udp, to_second, second.local_addr().unwrap());
        let stack: Arc<dyn Stack> = mock.clone();
        let sock = UdpSock::new();
        let (cap, budget) = (OpenConnections::new(None), ConnectionBudget::new(None));
        sock.dial(&stack, to_first, to_first, &cap, &budget)
            .expect("a routed socket connects");
        let again = sock.dial(&stack, to_second, to_second, &cap, &budget);
        wait_for(|table| sock.poll(table), PollMask::OUT);
        let result = sock.sendmsg(b"ping");
        second
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let recv_len = second.recv_from(&mut [0; 8]).map(|(n, _)| n).ok();
        sock.release();
        assert_eq!(
            (again, result.is_ok(), recv_len, mock.dialed_addresses()),
            (Ok(()), true, Some(4), vec![to_first, to_second]),
            "a UDP socket under a Mock, connected again to an IPv4 address its route sends to an \
             IPv6 peer, must connect and reach that peer, as a fresh socket of the routed \
             family would, the Mock reading back each connect once"
        );
    }

    // @behavior NW-227
    #[test]
    fn a_mock_reads_back_each_udp_connect_once() {
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let (to_x, to_y, to_z) = (
            SocketAddr::from(([93, 184, 216, 34], 53)),
            SocketAddr::from(([93, 184, 216, 35], 53)),
            SocketAddr::from(([93, 184, 216, 36], 53)),
        );
        let mock = Arc::new(crate::net::Mock::default());
        mock.route(IpProtocol::Udp, to_x, peer.local_addr().unwrap());
        mock.route(IpProtocol::Udp, to_y, peer.local_addr().unwrap());
        mock.refuse(IpProtocol::Udp, to_z, Errno::AddressNotAvailable);
        let stack: Arc<dyn Stack> = mock.clone();
        let (cap, budget) = (OpenConnections::new(None), ConnectionBudget::new(None));
        let socket = || UdpSock::new();
        let (first, second, third) = (socket(), socket(), socket());
        let answers = [
            first.dial(&stack, to_x, to_x, &cap, &budget),
            first.dial(&stack, to_y, to_y, &cap, &budget),
            second.dial(&stack, to_y, to_y, &cap, &budget),
            first.dial(&stack, to_z, to_z, &cap, &budget),
            third.dial(&stack, to_z, to_z, &cap, &budget),
        ];
        for sock in [first, second, third] {
            sock.release();
        }
        assert_eq!(
            (answers, mock.dialed_addresses()),
            (
                [
                    Ok(()),
                    Ok(()),
                    Ok(()),
                    Err(Errno::AddressNotAvailable),
                    Err(Errno::AddressNotAvailable)
                ],
                vec![to_x, to_y, to_y, to_z, to_z]
            ),
            "a Mock must read back each UDP connect once, a socket connected again or refused \
             as it connects again counting as one dial and a fresh socket to the same address \
             as another"
        );
    }

    // @behavior NW-088
    #[test]
    fn a_socket_connected_again_keeps_its_charge() {
        let first = UdpSocket::bind("127.0.0.1:0").unwrap();
        let second = UdpSocket::bind("127.0.0.1:0").unwrap();
        let stack: Arc<dyn Stack> = Arc::new(HostInet);
        let cap = OpenConnections::new(Some(1));
        let sock = UdpSock::new();
        let at = |peer: &UdpSocket| peer.local_addr().unwrap();
        let heard_by = |peer: &UdpSocket| {
            wait_for(|table| sock.poll(table), PollMask::OUT);
            sock.sendmsg(b"ping").unwrap();
            peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            peer.recv_from(&mut [0; 8])
                .map(|(_, from)| from.port())
                .ok()
        };
        let budget = ConnectionBudget::new(None);
        let once = sock.dial(&stack, at(&first), at(&first), &cap, &budget);
        let first_port = heard_by(&first);
        let again = sock.dial(&stack, at(&second), at(&second), &cap, &budget);
        let second_port = heard_by(&second);
        sock.release();
        assert_eq!(
            (
                once,
                again,
                first_port.is_some() && first_port == second_port
            ),
            (Ok(()), Ok(()), true),
            "a UDP socket's connect to a second peer under a cap of one must keep the charge the \
             socket holds, not answer EAGAIN, and the second peer must hear from the port the \
             first heard"
        );
    }

    // Linux alone keeps the first source address, so only there can this fail.
    // @behavior NW-321
    #[cfg(target_os = "linux")]
    #[test]
    fn a_socket_connected_again_sends_from_the_address_its_new_peer_is_reached_by() {
        // A host with no address but loopback has one source to send from.
        let own = super::super::resolv::interface_addrs()
            .unwrap()
            .into_iter()
            .find(|ip| ip.is_ipv4() && !ip.is_loopback())
            .unwrap_or(std::net::Ipv4Addr::LOCALHOST.into());
        let stack: Arc<dyn Stack> = Arc::new(HostInet);
        let (cap, budget) = (OpenConnections::new(None), ConnectionBudget::new(None));
        // The address the socket sends from, read from it rather than from a
        // peer, whose datagrams a host's firewall may drop.
        let sources_of = |peers: &[std::net::IpAddr]| {
            let sock = UdpSock::new();
            let sources: Vec<_> = peers
                .iter()
                .map(|ip| {
                    let at = SocketAddr::new(*ip, 9);
                    sock.dial(&stack, at, at, &cap, &budget)
                        .expect("an uncapped socket connects to this host");
                    let state = sock.state();
                    let (socket, _) = state.host.as_ref().expect("a dialed socket");
                    socket.local_addr().unwrap().ip()
                })
                .collect();
            sock.release();
            sources
        };
        let loopback = std::net::Ipv4Addr::LOCALHOST.into();
        assert_eq!(
            sources_of(&[loopback, own])[1..],
            sources_of(&[own]),
            "a UDP socket connected to a loopback peer and then to one at the host's own address \
             must send to the second from the address a fresh socket would, not from loopback"
        );
    }

    /// The host's own network, but for a socket connected again, whose route
    /// leads where the host refuses to repoint it: an IPv4 socket at an IPv6
    /// address.
    struct RefusesRepoint;

    impl Stack for RefusesRepoint {
        fn connect(&self, addr: SocketAddr) -> io::Result<std::net::TcpStream> {
            HostInet.connect(addr)
        }

        fn datagram_connect(&self, addr: SocketAddr) -> io::Result<UdpSocket> {
            HostInet.datagram_connect(addr)
        }

        fn route_connect(&self, _: SocketAddr, _: SocketAddr) -> io::Result<Option<SocketAddr>> {
            Ok(Some(SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, 9))))
        }
    }

    // @behavior NW-318
    #[test]
    fn a_socket_the_host_cannot_repoint_connects_again_from_a_fresh_one() {
        let peers = [(); 2].map(|()| UdpSocket::bind("127.0.0.1:0").unwrap());
        let stack: Arc<dyn Stack> = Arc::new(RefusesRepoint);
        let (cap, budget) = (OpenConnections::new(Some(1)), ConnectionBudget::new(None));
        let sock = UdpSock::new();
        let results = peers.each_ref().map(|peer| {
            let at = peer.local_addr().unwrap();
            let result = sock.dial(&stack, at, at, &cap, &budget);
            wait_for(|table| sock.poll(table), PollMask::OUT);
            let sent = sock.sendmsg(b"ping").is_ok();
            peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let recv_len = peer.recv_from(&mut [0; 8]).map(|(n, _)| n).ok();
            (result, sent, recv_len)
        });
        sock.release();
        assert_eq!(
            results,
            [(); 2].map(|()| (Ok(()), true, Some(4))),
            "a UDP socket's connect to a second peer the host cannot repoint its socket at must \
             succeed and reach that peer, still within a cap of one connection"
        );
    }

    // @behavior NW-053
    #[test]
    fn a_datagram_round_trips_with_one_peer() {
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let sock = connected_socket(peer.local_addr().unwrap());
        wait_for(|table| sock.poll(table), PollMask::OUT);
        sock.sendmsg(b"ping").unwrap();
        let mut request = [0; 16];
        let (n, from) = peer.recv_from(&mut request).unwrap();
        peer.send_to(b"PONG", from).unwrap();
        wait_for(|table| sock.poll(table), PollMask::IN);
        let mut answer = [0; 2];
        let (read, _) = sock.recvmsg(&mut answer).unwrap();
        let rest = sock.recvmsg(&mut [0; 2]);
        sock.release();
        assert_eq!(
            (&request[..n], &answer[..read], rest),
            (&b"ping"[..], &b"PO"[..], Err(Errno::WouldBlock)),
            "a UDP socket must send a datagram to its peer and read one back per read, cut to the \
             buffer, with the rest of it gone"
        );
    }

    // @behavior NW-070
    #[test]
    fn a_reset_the_host_reports_on_udp_reads_as_refused() {
        let reset = io::Error::from(io::ErrorKind::ConnectionReset);
        assert_eq!(
            to_udp_error(&reset),
            Errno::ConnectionRefused,
            "a UDP socket's failure the host reports as a reset, as Windows reports an ICMP port \
             unreachable, must answer ECONNREFUSED, as Linux's does"
        );
    }

    // @behavior NW-070
    #[test]
    fn a_udp_failure_is_answered_once() {
        // A port no test binds, privileged where the host has such ports, so it
        // answers unreachable and no socket, this one's own host socket among
        // them, can be handed it meanwhile.
        let sock = connected_socket(SocketAddr::from(([127, 0, 0, 1], 1)));
        wait_for(|table| sock.poll(table), PollMask::OUT);
        sock.sendmsg(b"ping").unwrap();
        wait_for(|table| sock.poll(table), PollMask::ERR);
        let first = sock.recvmsg(&mut [0; 4]);
        let again = sock.recvmsg(&mut [0; 4]);
        sock.release();
        assert_eq!(
            (first, again),
            (Err(Errno::ConnectionRefused), Err(Errno::WouldBlock)),
            "a UDP socket's read after a datagram to a closed port must answer ECONNREFUSED once \
             and then read on, as sock_error clears sk_err"
        );
    }

    #[test]
    fn a_datagram_past_what_udp_carries_is_refused() {
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let sock = connected_socket(peer.local_addr().unwrap());
        wait_for(|table| sock.poll(table), PollMask::OUT);
        let answer = sock.sendmsg(&vec![0; MAX_DATAGRAM + 1]);
        sock.release();
        assert_eq!(
            answer,
            Err(Errno::MessageTooLong),
            "UdpSock::sendmsg of a datagram past what IPv4 UDP carries must answer EMSGSIZE, as \
             udp_sendmsg does"
        );
    }
}
