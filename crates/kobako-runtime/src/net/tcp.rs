//! A TCP socket the guest holds, as Linux's `tcp_sock` behind a socket file.
//! The host socket is non-blocking and the reactor watches it: each change
//! moves what fits between the host socket and the socket's buffers, as a
//! softirq fills `sk_receive_queue`, then wakes the socket's wait queue. A
//! guest call moves what it can at once, so a buffer the guest drained reads
//! on without waiting for another event.

use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use socket2::{SockRef, Socket, TcpKeepalive};

use super::connections::{
    ConnectionBudget, ConnectionCharge, OpenConnections, orphans, try_charge_each,
};
use super::namespace::Namespace;
use super::skbuff::SkBuffHead;
use super::socket::{
    BindHash, Buffers, Destination, InetSock, ProtoOps, SkState, SockOpt, connect4, ensure_within,
    filter, filter_with, set_hop_limit, take_connect_outcome,
};
use super::stack::Stack;
use crate::Errno;
use crate::egress::{Protocol, Ruleset};
use crate::fork::CloseOnFork;
use crate::reactor::{Reactor, Ready, Registration, Timer};
use crate::trace::{EXCEPTION, Key, Span, Value};
use crate::vfs::PollMask;
use crate::wait::{PollTable, WaitQueueHead, poll_wait};

/// The most one host read moves at once.
const MAX_HOST_READ: usize = 16 * 1024;

/// Linux's keepalive defaults, `TCP_KEEPALIVE_TIME`, `TCP_KEEPALIVE_INTVL`,
/// and `TCP_KEEPALIVE_PROBES`, in seconds and probes.
const TCP_KEEPALIVE_TIME: u32 = 7200;
const TCP_KEEPALIVE_INTVL: u32 = 75;
const TCP_KEEPALIVE_PROBES: u32 = 9;

/// Linux's ceilings on each, past which a set answers EINVAL.
pub const MAX_TCP_KEEPIDLE: u32 = 32767;
pub const MAX_TCP_KEEPINTVL: u32 = 32767;
pub const MAX_TCP_KEEPCNT: u32 = 127;

/// How long an orphan waits on a peer that takes nothing, and at most how long
/// one keeps a place past its Invocation: the eight probes
/// `tcp_orphan_retries` allows, each waited out twice as long as the last
/// from `TCP_RTO_MIN`'s 200 ms.
const TCP_ORPHAN_TIMEOUT: Duration = Duration::from_millis(200 * ((1 << 9) - 1));

/// When a socket probes an idle peer, as `tcp_sock` keeps `keepalive_time`,
/// `keepalive_intvl`, and `keepalive_probes` beside `SOCK_KEEPOPEN`.
#[derive(Clone, Copy)]
struct KeepAlive {
    on: bool,
    idle: u32,
    interval: u32,
    count: u32,
}

impl KeepAlive {
    /// The probes as the host socket takes them.
    fn to_params(self) -> TcpKeepalive {
        TcpKeepalive::new()
            .with_time(Duration::from_secs(self.idle.into()))
            .with_interval(Duration::from_secs(self.interval.into()))
            .with_retries(self.count)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    /// Connected to nothing yet, as a fresh socket stands in `TCP_CLOSE`.
    Unconnected,
    Connecting,
    Connected,
    /// Closed by a failed connect, as `tcp_done` leaves a socket in
    /// `TCP_CLOSE` with both sides shut down; it may connect afresh.
    Failed,
    /// Closed once connected, by a reset or by both ends' FIN, as `tcp_done`
    /// leaves it beside `SS_CONNECTED`, so it never connects again. What
    /// arrived before still reads, the host socket kept while it holds some.
    Done,
}

impl Phase {
    /// Whether a failed connect, a reset, or both ends' FIN closed it.
    fn is_closed(&self) -> bool {
        matches!(self, Phase::Failed | Phase::Done)
    }

    /// The `sk_state` it stands in.
    fn sk_state(&self) -> SkState {
        match self {
            Phase::Connecting => SkState::SynSent,
            Phase::Connected => SkState::Established,
            Phase::Unconnected | Phase::Failed | Phase::Done => SkState::Close,
        }
    }
}

/// What a socket holds once released with bytes still to send, until they and
/// the FIN leave, as Linux keeps an orphan in `FIN_WAIT1`.
struct Orphan {
    /// The socket itself, kept alive as nothing else may hold it.
    _sock: Arc<TcpSock>,
    /// When it gives its peer up. Bytes taken move it on only while the
    /// Invocation runs, as the place held past that is every Invocation's.
    deadline: Instant,
    /// Runs the socket at `deadline`.
    timer: Timer,
    /// Its place among those sending past their Invocation, once that ended.
    charge: Option<ConnectionCharge>,
}

/// The host socket, which a forked child closes, as its parent alone sends on
/// it, and its place in the reactor.
type Host = (CloseOnFork<mio::net::TcpStream>, Registration);

struct State {
    phase: Phase,
    host: Option<Host>,
    /// What arrived and the guest has not read, as `sk_receive_queue`.
    receive_queue: SkBuffHead,
    /// The peer ended its side, as a read of zero answers.
    received_end: bool,
    /// What the guest wrote and the host has not taken, as `sk_write_queue`.
    write_queue: SkBuffHead,
    /// The FIN left, once the writing side was shut and the buffer drained.
    fin_sent: bool,
    /// What every inet socket holds. What arrived still reads once the
    /// reading side is shut.
    inet: InetSock,
    /// The keepalive probes the guest asked for; the host socket takes them
    /// as it is dialed.
    keepalive: KeepAlive,
    /// Whether each write leaves without Nagle's delay, as `TCP_NODELAY`
    /// sets `tp->nonagle`; Linux's default waits.
    nodelay: bool,
    /// Present while the socket sends on with nobody else holding it.
    orphan: Option<Orphan>,
    /// The `net:connect` span of the guest's connect under way, closed as
    /// it settles, as `inet_sock_set_state` traces `TCP_SYN_SENT` leaving.
    connect_span: Option<Span>,
}

impl State {
    /// The room left in the send buffer, as `sk_stream_wspace` takes what is
    /// queued from `sk_sndbuf`.
    fn stream_wspace(&self) -> usize {
        self.inet
            .buffers
            .sndbuf
            .saturating_sub(self.write_queue.len())
    }

    /// Whether the receive queue holds all its buffer allows, so the host
    /// socket may hold more.
    fn is_receive_queue_full(&self) -> bool {
        self.receive_queue.len() >= self.inet.buffers.rcvbuf
    }

    /// Fail unless a send may queue, as `sk_stream_wait_connect` answers one not
    /// connected: EAGAIN while it connects, a pending failure once, then
    /// EPIPE; and as `sk_stream_error` answers one past its failure or its
    /// writing side's shutdown: the failure once, then EPIPE.
    fn ensure_sendable(&mut self) -> Result<(), Errno> {
        match self.phase {
            Phase::Connecting => Err(Errno::WouldBlock),
            Phase::Connected if !self.inet.send_shutdown && self.inet.err.is_none() => Ok(()),
            _ => Err(self.inet.err.take().unwrap_or(Errno::BrokenPipe)),
        }
    }
}

/// The host socket the guest's options reach, until `phase` closed the
/// connection.
fn connected_host<'a>(host: &'a Option<Host>, phase: &Phase) -> Option<SockRef<'a>> {
    let (stream, _) = host.as_ref().filter(|_| !phase.is_closed())?;
    Some(SockRef::from(&**stream))
}

/// One TCP socket, shared by the socket file and the reactor.
pub struct TcpSock {
    state: Mutex<State>,
    /// What a guest's poll waits on.
    wait: Arc<WaitQueueHead>,
    stack: Arc<dyn Stack>,
    this: Weak<Self>,
}

impl TcpSock {
    /// A socket connected to nothing, which connects through `stack`, as
    /// `inet_create` makes one; its queues hold what their buffers allow.
    pub(crate) fn new(stack: Arc<dyn Stack>) -> Arc<Self> {
        Arc::new_cyclic(|this| Self {
            state: Mutex::new(State {
                phase: Phase::Unconnected,
                host: None,
                receive_queue: SkBuffHead::default(),
                received_end: false,
                write_queue: SkBuffHead::default(),
                fin_sent: false,
                inet: InetSock::new(Buffers::tcp()),
                keepalive: KeepAlive {
                    on: false,
                    idle: TCP_KEEPALIVE_TIME,
                    interval: TCP_KEEPALIVE_INTVL,
                    count: TCP_KEEPALIVE_PROBES,
                },
                nodelay: false,
                orphan: None,
                connect_span: None,
            }),
            wait: Arc::default(),
            stack,
            this: this.clone(),
        })
    }

    /// Whether the socket may begin a connect, as `__inet_stream_connect`
    /// switches on its state before anything else: one connecting answers
    /// `EALREADY`, one connected or reset `EISCONN`, and one a connect failed
    /// answers that failure once and stands unconnected again.
    fn check_state(&self) -> Result<(), Errno> {
        let mut state = self.state();
        match state.phase {
            Phase::Connecting => Err(Errno::AlreadyInProgress),
            Phase::Connected | Phase::Done => Err(Errno::AlreadyConnected),
            Phase::Failed => {
                let err = state.inet.err.take().unwrap_or(Errno::ConnectionAborted);
                Self::disconnect(&mut state);
                Err(err)
            }
            Phase::Unconnected => Ok(()),
        }
    }

    /// Dial `addr`, the guest having named `peer`, as `tcp_v4_connect` sends
    /// the SYN to one destination; the connect goes on without blocking, so
    /// this returns at once and a poll finds the socket writable once it
    /// settles. The socket counts against `open_connections` and the process
    /// until released, and spends one of `budget` as the SYN is about to
    /// leave; a full count or a spent budget answers `EAGAIN`, never a Trap,
    /// so one Sandbox cannot end another's run.
    pub(crate) fn dial(
        &self,
        addr: SocketAddr,
        peer: SocketAddr,
        open_connections: &Arc<OpenConnections>,
        budget: &ConnectionBudget,
    ) -> Result<(), Errno> {
        let mut state = self.state();
        let charge = state.inet.charge_connection(open_connections)?;
        budget.spend()?;
        if let Some(charge) = charge {
            state.inet.charge = Some(charge);
        }
        self.start_connect(&mut state, addr, peer);
        Ok(())
    }

    /// Hold the guest's `net:connect` span until its connect settles, or
    /// close it now with the failure that ended it: `refused` before the
    /// SYN, or the dial's own as it started.
    fn trace_connect(&self, span: Span, error: Option<&Errno>) {
        let mut state = self.state();
        match (error.or(state.inet.err.as_ref()), &state.phase) {
            (Some(err), _) => span.exit(&[(EXCEPTION, Value::errno_exception(err))]),
            (None, Phase::Connecting) => state.connect_span = Some(span.detach()),
            (None, _) => span.exit(&[]),
        }
    }

    /// Connect to `dest`, the destination the L7 proxy already judged by
    /// its name, through what the socket layer judges after the hooks: the
    /// socket's state, a port from `ports`, and the filter of each of
    /// `rulesets`. The hooks already judged the name the guest asked for, so
    /// they see no real address. The socket holds `charge`, the request's
    /// own, so a socket still sending once the request is released counts
    /// against the caps until it closes, as a guest's socket keeps its own.
    /// `spend` is asked once each filter admits the address, before the SYN
    /// leaves.
    pub(crate) fn connect_upstream(
        &self,
        ports: &Arc<BindHash>,
        rulesets: &[Ruleset],
        dest: &Destination,
        charge: &Arc<ConnectionCharge>,
        spend: impl FnOnce() -> Result<(), Errno>,
    ) -> Result<(), Errno> {
        self.check_state()?;
        self.state().inet.charge = Some(charge.clone());
        self.connect_from_port(ports, || {
            let addrs = rulesets
                .iter()
                .map(|ruleset| filter_with(ruleset, &*self.stack, dest, Protocol::Http))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| Errno::PermissionDenied)?;
            let real = *addrs.first().ok_or(Errno::PermissionDenied)?;
            spend()?;
            self.start_connect(&mut self.state(), real, real);
            Ok(())
        })
    }

    /// Hold a port from `ports`, then `connect`, putting the port back if it
    /// fails, as `tcp_v4_connect` hashes a port before the SYN meets the
    /// filter and its one `failure:` puts it.
    fn connect_from_port(
        &self,
        ports: &Arc<BindHash>,
        connect: impl FnOnce() -> Result<(), Errno>,
    ) -> Result<(), Errno> {
        self.hash_connect(ports)?;
        connect().inspect_err(|_| self.state().inet.put_port())
    }

    /// Begin connecting to `addr` for the guest's `peer`: no failure pending,
    /// as `tcp_connect_init` clears `sk_err`, then the host socket's dial.
    fn start_connect(&self, state: &mut State, addr: SocketAddr, peer: SocketAddr) {
        state.inet.err = None;
        state.inet.peer = Some(peer);
        state.phase = Phase::Connecting;
        self.dial_host(state, addr);
    }

    /// The queue a task or a poll waits on for this socket, as `sk_sleep`
    /// answers a socket's wait queue.
    pub(crate) fn sk_sleep(&self) -> &Arc<WaitQueueHead> {
        &self.wait
    }

    /// Hold a free port from `ports` as the guest's own, unless one is held.
    pub(crate) fn hash_connect(&self, ports: &Arc<BindHash>) -> Result<(), Errno> {
        self.state().inet.hash_connect(ports)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Start connecting the host socket to `addr`, or fail the connect. The
    /// dial registers on the reactor running as it dials, so a reactor that
    /// stopped meanwhile is replaced, not waited on.
    fn dial_host(&self, state: &mut State, addr: SocketAddr) {
        let outcome = Reactor::current().and_then(|reactor| {
            let stream = self.stack.connect(addr)?;
            // The guest's own setsockopt already took each option, so one the
            // host socket refuses as it dials is no part of the connect's
            // outcome, which is what the guest reads.
            let _ = Self::set_options(&SockRef::from(&stream), state);
            let mut stream = CloseOnFork::new(mio::net::TcpStream::from_std(stream));
            let ready: Weak<dyn Ready> = self.this.clone();
            // A connect settles as the host socket turns writable.
            let registration = reactor.register(&mut *stream, ready, true)?;
            Ok((stream, registration))
        });
        match outcome {
            Ok(host) => state.host = Some(host),
            Err(err) => Self::done_with_error(state, Errno::from_io_error(&err)),
        }
    }

    /// Give the host socket `socket` the options the guest set.
    fn set_options(socket: &Socket, state: &State) -> io::Result<()> {
        socket.set_tcp_keepalive(&state.keepalive.to_params())?;
        socket.set_keepalive(state.keepalive.on)?;
        socket.set_tcp_nodelay(state.nodelay)?;
        set_hop_limit(socket, state.inet.uc_ttl)
    }

    /// End the socket on `err`, as `tcp_done_with_error` does after a failed
    /// connect or a reset: what is queued to send dropped, then `tcp_done`,
    /// with the failure pending.
    fn done_with_error(state: &mut State, err: Errno) {
        Self::end_connect_span(state, &err);
        state.write_queue.purge();
        Self::done(state);
        state.inet.err = Some(err);
    }

    /// End a socket whose peer's end was read on the reset `events` report,
    /// as `tcp_reset` sets `sk_err` whatever the socket last read: no read
    /// asks the host socket past the end, so only the event tells. The host
    /// socket's pending error names the failure where it holds one, and
    /// otherwise EPIPE, as `tcp_reset` answers a socket in `TCP_CLOSE_WAIT`.
    fn reset_past_end(state: &mut State, events: PollMask) {
        if state.phase != Phase::Connected || !state.received_end {
            return;
        }
        let error = state
            .host
            .as_ref()
            .and_then(|(stream, _)| stream.take_error().ok().flatten());
        let errno = match error {
            Some(err) => Errno::from_io_error(&err),
            None if events.contains(PollMask::HUP) && !state.fin_sent => Errno::BrokenPipe,
            None => return,
        };
        Self::done_with_error(state, errno);
    }

    /// End the socket, as `tcp_done` does: `TCP_CLOSE`, both sides shut
    /// down, its port given back. Linux ends one whose FIN left once the
    /// peer's arrived and its own was acknowledged; no acknowledgement shows
    /// through a host socket, so the two FINs alone end it here. A receive
    /// queue that is full leaves the rest in the host socket, which stays until
    /// the guest drained it.
    fn done(state: &mut State) {
        if state.received_end || !state.is_receive_queue_full() {
            Self::close_host(state);
        }
        state.inet.put_port();
        state.phase = match state.phase {
            Phase::Connected => Phase::Done,
            _ => Phase::Failed,
        };
    }

    /// Close the span of a connect under way with `err`, as
    /// `inet_sock_set_state` fires as the socket leaves `SYN_SENT`.
    fn end_connect_span(state: &mut State, err: &Errno) {
        if let Some(span) = state.connect_span.take() {
            span.exit(&[(EXCEPTION, Value::errno_exception(err))]);
        }
    }

    /// Return a socket whose connect failed or was given up to one never
    /// connected, as `tcp_disconnect` clears what the connect left.
    fn disconnect(state: &mut State) {
        state.phase = Phase::Unconnected;
        state.receive_queue.purge();
        state.received_end = false;
        state.inet.rcv_shutdown = false;
        state.write_queue.purge();
        state.inet.send_shutdown = false;
        state.fin_sent = false;
        state.inet.err = None;
        state.inet.peer = None;
        state.inet.put_port();
    }

    /// Let the host socket go, ending the connection with a FIN.
    fn close_host(state: &mut State) {
        if let Some(stream) = Self::take_host(state) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    /// The host socket, deregistered from the reactor for its caller to end;
    /// none in a forked child, which closed its copy as it started and whose
    /// number may be another's by now.
    fn take_host(state: &mut State) -> Option<CloseOnFork<mio::net::TcpStream>> {
        let (mut stream, registration) = state.host.take()?;
        registration.deregister(&mut *stream);
        registration.is_own().then_some(stream)
    }

    /// Move what the host socket takes and holds now, without blocking, then
    /// have the reactor watch for room only while something waits for it.
    fn pump(&self, state: &mut State) {
        if state.phase == Phase::Connecting {
            self.finish_connect(state);
        }
        if state.phase == Phase::Connected {
            match Self::move_bytes(state) {
                Ok(()) if state.fin_sent && state.received_end => Self::done(state),
                Ok(()) => {}
                Err(err) => Self::done_with_error(state, err),
            }
        } else if state.phase == Phase::Done && state.host.is_some() {
            Self::receive_past_failure(state, state.inet.err.clone().as_ref());
            if state.received_end || !state.is_receive_queue_full() {
                Self::close_host(state);
            }
        }
        let nospace = state.phase == Phase::Connecting || !state.write_queue.is_empty();
        if let Some((stream, registration)) = state.host.as_mut() {
            registration.set_nospace(&mut **stream, nospace);
        }
    }

    /// Read what arrived and write what is queued, until the host socket
    /// would block; a failure either way is the connection's end. What
    /// arrived before a write failed is read first, as `tcp_reset` leaves
    /// the receive queue to be read. An orphan's peer sending on resets it, so
    /// no FIN leaves ahead of that to read as a whole stream's end.
    fn move_bytes(state: &mut State) -> Result<(), Errno> {
        Self::receive(state)?;
        if state.orphan.is_some() && !state.receive_queue.is_empty() {
            return Ok(());
        }
        Self::transmit(state).inspect_err(|err| Self::receive_past_failure(state, Some(err)))
    }

    /// Read what arrived before the connection failed with `err`. A write
    /// answering ECONNRESET took the host socket's failure, so the zero read
    /// after it is no peer's end; a reset past the peer's FIN answers EPIPE.
    fn receive_past_failure(state: &mut State, err: Option<&Errno>) {
        let received_end = state.received_end;
        let _ = Self::receive(state);
        if err == Some(&Errno::ConnectionReset) {
            state.received_end = received_end;
        }
    }

    /// Read what arrived until the host socket would block. The receive
    /// queue takes no more than its buffer, so the host socket keeps the rest
    /// and pushes back on the peer.
    fn receive(state: &mut State) -> Result<(), Errno> {
        let Some((stream, _)) = state.host.as_mut() else {
            return Ok(());
        };
        let mut chunk = [0; MAX_HOST_READ];
        let rcvbuf = state.inet.buffers.rcvbuf;
        while state.receive_queue.len() < rcvbuf && !state.received_end {
            let room = (rcvbuf - state.receive_queue.len()).min(MAX_HOST_READ);
            match stream.read(&mut chunk[..room]) {
                Ok(0) => state.received_end = true,
                Ok(n) => state.receive_queue.push(&chunk[..n]),
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                Err(err) => return Err(Errno::from_io_error(&err)),
            }
        }
        Ok(())
    }

    /// Write what is queued until the host socket would block, then the FIN
    /// a writing side shut down owes.
    fn transmit(state: &mut State) -> Result<(), Errno> {
        let Some((stream, _)) = state.host.as_mut() else {
            return Ok(());
        };
        let prior_qlen = state.write_queue.len();
        while !state.write_queue.is_empty() {
            match stream.write(state.write_queue.front()) {
                Ok(n) => state.write_queue.advance(n),
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                Err(err) => return Err(Errno::from_io_error(&err)),
            }
        }
        if state.write_queue.len() < prior_qlen {
            state.inet.buffers.sndbuf_expand();
        }
        if state.inet.send_shutdown && state.write_queue.is_empty() && !state.fin_sent {
            let _ = stream.shutdown(Shutdown::Write);
            state.fin_sent = true;
        }
        Ok(())
    }

    /// Finish the connect under way once the host did, as `SO_ERROR` answers a
    /// non-blocking `connect`: connected, or failed with what the host saw.
    fn finish_connect(&self, state: &mut State) {
        let Some((stream, _)) = state.host.as_ref() else {
            return;
        };
        let failure = match take_connect_outcome(stream) {
            None => return,
            Some(Ok(())) => {
                state.phase = Phase::Connected;
                state.inet.buffers.sndbuf_expand();
                if let Some(span) = state.connect_span.take() {
                    span.exit(&[]);
                }
                return;
            }
            Some(Err(err)) => err,
        };
        Self::done_with_error(state, Errno::from_io_error(&failure));
    }

    /// Move what can move, then wake every poller, since what a poll finds
    /// may have changed. An orphan whose bytes and FIN left, or whose
    /// connection ended, lets go of itself; one the peer sends to resets the
    /// connection, as Linux resets data arriving after `__tcp_close`, and so
    /// does one past its deadline.
    fn pump_and_wake(&self, mut state: MutexGuard<'_, State>) {
        let prior_qlen = state.write_queue.len();
        self.pump(&mut state);
        let reset = state.orphan.is_some()
            && (!state.receive_queue.is_empty() || self.has_timed_out(&mut state, prior_qlen));
        if reset {
            Self::reset_host(&mut state);
        }
        let settled = state.orphan.is_some()
            && (reset
                || state.phase != Phase::Connected
                || (state.write_queue.is_empty() && state.fin_sent));
        let orphan = settled.then(|| Self::destroy(&mut state)).flatten();
        drop(state);
        self.wait.wake_up();
        drop(orphan);
    }

    /// Whether an orphan's deadline passed with bytes still queued. While its
    /// Invocation runs, any of the `prior_qlen` bytes taken move the deadline on,
    /// as an acknowledgement clears `icsk_probes_out`. Past that none do, so a
    /// peer taking a byte at a time keeps no place from other Invocations.
    fn has_timed_out(&self, state: &mut State, prior_qlen: usize) -> bool {
        if state.write_queue.is_empty() {
            return false;
        }
        let taken = state.write_queue.len() < prior_qlen;
        let is_past_invocation = state.orphan.as_ref().is_some_and(|o| o.charge.is_some());
        let timer = (taken && !is_past_invocation)
            .then(|| self.arm_orphan_timer(state))
            .flatten();
        let Some(orphan) = state.orphan.as_mut() else {
            return false;
        };
        if let Some((deadline, timer)) = timer {
            (orphan.deadline, orphan.timer) = (deadline, timer);
        }
        Instant::now() >= orphan.deadline
    }

    /// A deadline `TCP_ORPHAN_TIMEOUT` from now, and the timer running the
    /// socket then.
    fn arm_orphan_timer(&self, state: &State) -> Option<(Instant, Timer)> {
        let (_, registration) = state.host.as_ref()?;
        let deadline = Instant::now() + TCP_ORPHAN_TIMEOUT;
        Some((
            deadline,
            registration.repoll_at(deadline, self.this.clone()),
        ))
    }

    /// Have the socket hold itself while it sends what is queued and then its
    /// FIN, as `sock_orphan` leaves one in `__tcp_close`.
    fn orphan(&self, state: &mut State) {
        state.inet.mark_shutdown(Shutdown::Both);
        if let Some(sock) = self.this.upgrade()
            && let Some((deadline, timer)) = self.arm_orphan_timer(state)
        {
            state.orphan = Some(Orphan {
                _sock: sock,
                deadline,
                timer,
                charge: None,
            });
        }
    }

    /// Close the host socket with a zero linger and no FIN, so its peer reads
    /// a reset.
    fn reset_host(state: &mut State) {
        if let Some(stream) = Self::take_host(state) {
            let _ = SockRef::from(&*stream).set_linger(Some(Duration::ZERO));
        }
    }

    /// Give back the socket's charge and memory and close the host socket, as
    /// `inet_csk_destroy_sock` ends one nothing holds, answering what an
    /// orphan held for its caller to drop past the lock.
    fn destroy(state: &mut State) -> Option<Orphan> {
        // A connect under way ends with the socket, as `tcp_close` takes one
        // in `SYN_SENT` straight to `TCP_CLOSE`; its span closes as forced.
        state.connect_span = None;
        state.write_queue.purge();
        state.inet.release();
        Self::close_host(state);
        state.orphan.take()
    }

    /// How many bytes arrived that nothing has read, as Linux's `SIOCINQ`
    /// reads, so a test sees what the reactor queued.
    #[cfg(test)]
    pub(crate) fn inq(&self) -> usize {
        self.state().receive_queue.len()
    }

    /// Lock the host socket's send buffer at `size`, so the host stops
    /// taking bytes once it holds that many, as a test needs a connection
    /// still sending.
    #[cfg(test)]
    pub(crate) fn lock_host_send_buffer(&self, size: usize) {
        if let Some((stream, _)) = self.state().host.as_ref() {
            SockRef::from(&**stream)
                .set_send_buffer_size(size)
                .expect("the host socket takes a send buffer size");
        }
    }

    /// Close the socket as its Invocation ends, as `do_exit` closes a
    /// process's files, waiting for nothing: whoever waits on it wakes with
    /// `ECONNABORTED`, and bytes still queued leave from here on, within
    /// what the process sends past its Invocations.
    pub(crate) fn exit(&self) {
        self.exit_within(orphans());
    }

    /// The same, a socket still sending charged to `orphans`: past its limit
    /// the connection resets, as `__tcp_close` resets one where
    /// `tcp_check_oom` finds too many.
    fn exit_within(&self, orphans: &Arc<OpenConnections>) {
        let mut state = self.state();
        let is_sending = state.orphan.is_some()
            || (state.phase == Phase::Connected
                && !state.write_queue.is_empty()
                && state.receive_queue.is_empty());
        if is_sending && let Some(charge) = try_charge_each(vec![orphans.clone()]) {
            if state.orphan.is_none() {
                state.inet.err = Some(Errno::ConnectionAborted);
            }
            self.orphan(&mut state);
            if let Some(orphan) = state.orphan.as_mut() {
                orphan.charge = Some(charge);
            }
            self.pump_and_wake(state);
            return;
        }
        if !std::mem::take(&mut state.receive_queue).is_empty() {
            Self::reset_host(&mut state);
        }
        drop(state);
        self.abort();
    }

    /// End the socket from outside, as the reactor stopping does, the way
    /// `tcp_abort` ends one: a connect under way or a connection fails with
    /// `ECONNABORTED` and wakes whoever waits on it, and one with bytes still
    /// to send resets, so its peer never reads a cut stream as whole.
    pub(crate) fn abort(&self) {
        let mut state = self.state();
        if !state.write_queue.is_empty() {
            Self::reset_host(&mut state);
        }
        if matches!(state.phase, Phase::Connecting | Phase::Connected) {
            Self::done_with_error(&mut state, Errno::ConnectionAborted);
        }
        let orphan = Self::destroy(&mut state);
        drop(state);
        self.wait.wake_up();
        drop(orphan);
    }

    /// How the connect under way ended, as a non-blocking connect reads it
    /// through `SO_ERROR`: `EAGAIN` while it is under way; success once
    /// connected; otherwise the failure pending, taken once as `sock_error`
    /// takes `sk_err`, or `ENOTCONN` when none is.
    pub fn take_connect_outcome(&self) -> Result<(), Errno> {
        let mut state = self.state();
        match &state.phase {
            Phase::Connecting => Err(Errno::WouldBlock),
            Phase::Connected => Ok(()),
            Phase::Unconnected | Phase::Failed | Phase::Done => {
                Err(state.inet.err.take().unwrap_or(Errno::NotConnected))
            }
        }
    }

    /// Whether a connect is under way, as a socket in `TCP_SYN_SENT` is.
    pub fn is_connecting(&self) -> bool {
        self.state().phase == Phase::Connecting
    }

    /// How many bytes a send would take now: what the send buffer has left.
    pub fn send_room(&self) -> usize {
        self.state().stream_wspace()
    }

    /// Queue all of `buf`, which the room asked before promised. A send
    /// buffer that shrank since takes none of it, failing whole with ENOBUFS
    /// rather than leave the peer a stream with a gap.
    pub fn send_whole(&self, buf: &[u8]) -> Result<(), Errno> {
        let mut state = self.state();
        state.ensure_sendable()?;
        if buf.is_empty() {
            return Ok(());
        }
        if state.stream_wspace() < buf.len() {
            return Err(Errno::NoBufferSpace);
        }
        state.write_queue.push(buf);
        self.pump_and_wake(state);
        Ok(())
    }

    /// Leave `err`, which a send took, for the read that follows what arrived.
    pub(crate) fn report_error(&self, err: Errno) {
        self.state().inet.err = Some(err);
    }

    /// Whether everything sent has left for the host, as Linux's `SIOCOUTQ`
    /// reads zero.
    pub fn is_drained(&self) -> bool {
        self.state().write_queue.is_empty()
    }

    /// Change what the host socket takes; a socket dialed already passes the
    /// change to its host socket at once, and keeps what it held should the
    /// host refuse, as a failed `setsockopt` changes nothing.
    fn set_options_with(&self, change: impl FnOnce(&mut State)) -> Result<(), Errno> {
        let mut state = self.state();
        let old = (state.keepalive, state.nodelay, state.inet.uc_ttl);
        change(&mut state);
        let Some(host) = connected_host(&state.host, &state.phase) else {
            return Ok(());
        };
        let outcome = Self::set_options(&host, &state);
        outcome.map_err(|err| {
            (state.keepalive, state.nodelay, state.inet.uc_ttl) = old;
            Errno::from_io_error(&err)
        })
    }
}

impl Ready for TcpSock {
    fn on_event(&self, events: PollMask) {
        let mut state = self.state();
        if events.contains(PollMask::HUP) || events.contains(PollMask::ERR) {
            Self::reset_past_end(&mut state, events);
        }
        self.pump_and_wake(state);
    }

    fn abort(&self) {
        TcpSock::abort(self);
    }
}

/// TCP's answers for its socket file, as `inet_stream_ops` hands each call to
/// `tcp_prot`.
impl ProtoOps for TcpSock {
    /// The socket's state first, then `net`'s `connect4`, then a port, the
    /// ruleset, and the dial within the connection caps, as
    /// `inet_stream_connect` runs `connect4` only on a socket connected to
    /// nothing and `tcp_v4_connect` hashes a port before the SYN meets the
    /// filter. A refused destination puts the port back, as that failure
    /// does.
    fn connect(
        &self,
        net: &Namespace,
        addr: SocketAddr,
        open_connections: &Arc<OpenConnections>,
        budget: &ConnectionBudget,
    ) -> Result<(), Errno> {
        self.check_state()?;
        let dest = connect4(net, addr, Protocol::Tcp)?;
        self.connect_from_port(net.ports_of(Protocol::Tcp), || {
            let span = Span::enter(
                "net:connect",
                &[(Key::Borrowed("address"), Value::text(addr.to_string()))],
            );
            let connection = filter(net, &dest, Protocol::Tcp).and_then(|real| {
                if let Some(span) = &span {
                    span.record(&[(Key::Borrowed("real_address"), Value::text(real.to_string()))]);
                }
                self.dial(real, addr, open_connections, budget)
            });
            if let Some(span) = span {
                self.trace_connect(span, connection.as_ref().err());
            }
            connection
        })
    }

    /// A socket connecting or connected holds its own end already, as
    /// `inet_hash_connect` binds one past `TCP_CLOSE`; one a failed connect or
    /// a reset closed is back in `TCP_CLOSE`.
    fn bind(&self, net: &Namespace, addr: SocketAddr) -> Result<(), Errno> {
        let mut state = self.state();
        let sk_state = state.phase.sk_state();
        state.inet.bind(addr, sk_state, net.ports_of(Protocol::Tcp))
    }

    /// What the receive buffer holds, up to `buf`'s length, as
    /// `tcp_recvmsg_locked` copies what is queued first. A drained buffer then
    /// answers the peer's end as zero, ahead of any failure as `SOCK_DONE`
    /// is, then a pending failure once; it answers EAGAIN until either comes,
    /// and ENOTCONN on a socket that never connected.
    fn recvmsg(&self, buf: &mut [u8]) -> Result<(usize, Option<SocketAddr>), Errno> {
        let mut state = self.state();
        if !state.receive_queue.is_empty() {
            let take = state.receive_queue.read_into(buf);
            self.pump_and_wake(state);
            return Ok((take, None));
        }
        if state.received_end {
            return Ok((0, None));
        }
        if let Some(err) = state.inet.err.take() {
            return Err(err);
        }
        match state.phase {
            _ if state.inet.rcv_shutdown => Ok((0, None)),
            Phase::Failed | Phase::Done => Ok((0, None)),
            Phase::Unconnected => Err(Errno::NotConnected),
            Phase::Connecting | Phase::Connected => Err(Errno::WouldBlock),
        }
    }

    /// Queue what fits of `buf`, sent as the host socket takes it; a full
    /// buffer answers EAGAIN, and a socket that may not send answers why.
    fn sendmsg(&self, buf: &[u8]) -> Result<usize, Errno> {
        let mut state = self.state();
        state.ensure_sendable()?;
        let copy = buf.len().min(state.stream_wspace());
        if copy == 0 && !buf.is_empty() {
            return Err(Errno::WouldBlock);
        }
        state.write_queue.push(&buf[..copy]);
        self.pump_and_wake(state);
        Ok(copy)
    }

    /// As `tcp_poll` answers: hung up in `TCP_CLOSE` or with both sides shut
    /// down, readable once the reading side is, and writable unless it
    /// connects, always so once its writing side is shut down and otherwise
    /// once the room left is half what is queued, as
    /// `__sk_stream_is_writeable` asks, and the memory takes a send, so a
    /// writable stream always has room to promise.
    fn poll(&self, table: Option<&mut PollTable>) -> PollMask {
        poll_wait(&self.wait, table);
        let state = self.state();
        let closed = state.phase == Phase::Unconnected || state.phase.is_closed();
        let rcv_shutdown = state.received_end || state.inet.rcv_shutdown || state.phase.is_closed();
        let send_shutdown = state.inet.send_shutdown || state.phase.is_closed();
        let mut mask = PollMask::default();
        if closed || (rcv_shutdown && send_shutdown) {
            mask = mask | PollMask::HUP;
        }
        if !state.receive_queue.is_empty() || rcv_shutdown {
            mask = mask | PollMask::IN;
        }
        let writable =
            state.stream_wspace() >= state.write_queue.len() / 2 && state.stream_wspace() > 0;
        if state.phase != Phase::Connecting && (send_shutdown || writable) {
            mask = mask | PollMask::OUT;
        }
        if state.inet.err.is_some() {
            mask = mask | PollMask::ERR;
        }
        mask
    }

    /// Shut the writing side down once what is queued is sent, or the reading
    /// side, which still reads what arrived, as `inet_shutdown` sets
    /// `SEND_SHUTDOWN` and `RCV_SHUTDOWN`; a socket not connected marks them
    /// and answers `ENOTCONN`. One still connecting is disconnected instead,
    /// back to unconnected with nothing marked and `ECONNRESET` pending, as
    /// `inet_shutdown` disconnects one in `TCP_SYN_SENT` and
    /// `tcp_disconnect` sets `sk_err`; it keeps its charge until released.
    fn shutdown(&self, how: Shutdown) -> Result<(), Errno> {
        let mut state = self.state();
        if state.phase == Phase::Connecting {
            Self::close_host(&mut state);
            Self::disconnect(&mut state);
            Self::end_connect_span(&mut state, &Errno::ConnectionReset);
            state.inet.err = Some(Errno::ConnectionReset);
            drop(state);
            self.wait.wake_up();
            return Ok(());
        }
        let sk_state = state.phase.sk_state();
        let shut = state.inet.shutdown(how, sk_state);
        self.pump_and_wake(state);
        shut
    }

    fn protocol(&self) -> Protocol {
        Protocol::Tcp
    }

    fn getname(&self, peer: bool) -> Result<SocketAddr, Errno> {
        let state = self.state();
        state.inet.getname(peer, state.phase.sk_state())
    }

    /// Its own keepalive flag and probes, never the host's, beside the
    /// buffers and the hop limit.
    fn getsockopt(&self, opt: SockOpt) -> Result<u32, Errno> {
        let state = self.state();
        match opt {
            SockOpt::KeepAlive => Ok(u32::from(state.keepalive.on)),
            SockOpt::KeepIdle => Ok(state.keepalive.idle),
            SockOpt::KeepIntvl => Ok(state.keepalive.interval),
            SockOpt::KeepCnt => Ok(state.keepalive.count),
            SockOpt::NoDelay => Ok(u32::from(state.nodelay)),
            _ => state.inet.getsockopt(opt),
        }
    }

    /// The probes and the hop limit reach a host socket already dialed at
    /// once; each probe bound is Linux's, as `tcp_sock_set_keepidle` and its
    /// kin refuse past it with EINVAL.
    fn setsockopt(&self, opt: SockOpt, value: u32) -> Result<(), Errno> {
        match opt {
            SockOpt::KeepAlive => self.set_options_with(|state| state.keepalive.on = value != 0),
            SockOpt::KeepIdle => {
                ensure_within(value, MAX_TCP_KEEPIDLE)?;
                self.set_options_with(|state| state.keepalive.idle = value)
            }
            SockOpt::KeepIntvl => {
                ensure_within(value, MAX_TCP_KEEPINTVL)?;
                self.set_options_with(|state| state.keepalive.interval = value)
            }
            SockOpt::KeepCnt => {
                ensure_within(value, MAX_TCP_KEEPCNT)?;
                self.set_options_with(|state| state.keepalive.count = value)
            }
            SockOpt::NoDelay => self.set_options_with(|state| state.nodelay = value != 0),
            _ => {
                let mut guard = self.state();
                let state = &mut *guard;
                let host = connected_host(&state.host, &state.phase);
                state.inet.setsockopt(opt, value, host)
            }
        }
    }

    /// Let go of the socket once every view is gone, as `sock_close` runs on
    /// the last `fput` and `__tcp_close` closes it: bytes still queued leave
    /// before the FIN, the socket holding itself and its charge until then,
    /// as Linux's orphan holds no descriptor yet stays a connection, and
    /// bytes that arrived unread reset the connection instead. One its
    /// Invocation's end closed already goes on as that left it.
    fn release(&self) {
        let mut state = self.state();
        if state.orphan.is_some() {
            return;
        }
        let unread = !std::mem::take(&mut state.receive_queue).is_empty();
        if unread {
            Self::reset_host(&mut state);
        } else if state.phase == Phase::Connected && !state.write_queue.is_empty() {
            self.orphan(&mut state);
            self.pump_and_wake(state);
            return;
        }
        let orphan = Self::destroy(&mut state);
        drop(state);
        self.wait.wake_up();
        drop(orphan);
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    use super::*;
    use crate::net::MAX_SOCKET_BUFFER;
    use crate::net::socket::testing::wait_for;
    use crate::net::testing::Invocation;
    use crate::net::{HostInet, sock_alloc_file};
    use crate::vfs::File;

    /// A socket connecting to `addr` through the host.
    fn dial(addr: SocketAddr) -> Arc<TcpSock> {
        let sock = TcpSock::new(Arc::new(HostInet));
        sock.dial(
            addr,
            addr,
            &OpenConnections::new(None),
            &ConnectionBudget::new(None),
        )
        .expect("an uncapped socket connects");
        sock
    }

    /// A network whose ruleset admits 127.0.0.1 on `ports`, holding at most
    /// `open` connections at once.
    fn loopback(ports: &[u16], open: Option<usize>) -> Invocation {
        use crate::egress::{Builder, Egress, Endpoint};
        let mut entry = Builder::default();
        for port in ports {
            entry.endpoint(
                Endpoint::new("127.0.0.1", *port)
                    .unwrap()
                    .with_protocol(Protocol::Tcp),
            );
        }
        let egress = Egress::new("loopback", Arc::new(entry)).unwrap();
        Invocation::new(
            &[&egress],
            Arc::new(HostInet),
            Arc::new(HostInet),
            open,
            None,
        )
        .expect("the endpoints compile")
    }

    /// `sock`'s `->connect` to `to` in `net`, charging `net`'s connections.
    fn proto_connect(net: &Invocation, sock: &TcpSock, to: SocketAddr) -> Result<(), Errno> {
        ProtoOps::connect(sock, net, to, &net.open_connections, &net.connection_budget)
    }

    /// A socket file connecting to a loopback listener, and the peer the
    /// listener accepted.
    fn connected_socket() -> (Arc<TcpSock>, File, std::net::TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let sock = dial(listener.local_addr().unwrap());
        let file = sock_alloc_file(sock.clone(), &Arc::default());
        let (peer, _) = listener.accept().expect("the listener accepts");
        peer.set_read_timeout(Some(crate::sched::testing::MAX_WAIT))
            .expect("an open connection takes a read timeout");
        wait_for(|table| file.poll(table), PollMask::OUT);
        (sock, file, peer)
    }

    /// What tells that the reactor ran it.
    struct TellsTurn(Mutex<std::sync::mpsc::Sender<()>>);

    impl Ready for TellsTurn {
        fn on_event(&self, _events: PollMask) {
            let _ = self.0.lock().unwrap().send(());
        }

        fn abort(&self) {}
    }

    /// Wait until the reactor handed out every event it took before now, as
    /// it runs a repoll past those events: the one a connect ended on wakes
    /// its waiters only after a poll can find the socket connected.
    fn wait_for_a_reactor_turn(sock: &TcpSock) {
        let (tx, rx) = std::sync::mpsc::channel();
        let turn: Arc<dyn Ready> = Arc::new(TellsTurn(Mutex::new(tx)));
        if let Some((_, registration)) = sock.state().host.as_ref() {
            registration.repoll(Arc::downgrade(&turn));
        }
        rx.recv_timeout(crate::sched::testing::MAX_WAIT)
            .expect("the reactor runs what asked for a turn");
    }

    /// Wait until what the socket wrote reached `peer`, so its close finds
    /// bytes unread and resets, as Linux's `tcp_close` does.
    fn wait_until_arrived(peer: &std::net::TcpStream) {
        peer.set_read_timeout(Some(crate::sched::testing::MAX_WAIT))
            .unwrap();
        let result = peer.peek(&mut [0; 1]);
        assert!(
            result.as_ref().is_ok_and(|n| *n > 0),
            "the bytes the socket wrote never reached its peer, got {result:?}"
        );
    }

    // @behavior NW-116
    #[test]
    fn a_stream_holds_its_receive_buffer_until_the_guest_reads() {
        let (sock, file, mut peer) = connected_socket();
        let data = (0..=250u8).cycle().take(1 << 20).collect::<Vec<_>>();
        let expected = data.clone();
        let writer = std::thread::spawn(move || peer.write_all(&data));
        // Each poll moves what the host socket holds into the queue.
        let start = std::time::Instant::now();
        let rcvbuf = sock.state().inet.buffers.rcvbuf;
        while sock.state().receive_queue.len() < rcvbuf && start.elapsed() < Duration::from_secs(10)
        {
            file.poll(None);
            std::thread::sleep(Duration::from_millis(1));
        }
        file.poll(None);
        let queue_len = sock.state().receive_queue.len();
        let mut actual = Vec::new();
        let mut buf = [0; 4096];
        while actual.len() < expected.len() && start.elapsed() < Duration::from_secs(10) {
            match sock.recvmsg(&mut buf) {
                Ok((0, _)) => break,
                Ok((n, _)) => actual.extend_from_slice(&buf[..n]),
                Err(_) => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        writer.join().unwrap().expect("the peer writes");
        assert!(
            queue_len == rcvbuf && actual == expected,
            "a 1 MiB stream the guest has not read must queue no more than its {rcvbuf}-byte \
             receive buffer, then reach the guest whole and in order; held {queue_len}, got {} bytes",
            actual.len()
        );
    }

    // @behavior NW-239
    #[test]
    fn a_write_past_the_send_buffer_waits_for_the_queue_to_drain() {
        let (sock, file, mut peer) = connected_socket();
        sock.lock_host_send_buffer(4096);
        let chunk = [7; 1024];
        let mut total = 0;
        let err = loop {
            match sock.sendmsg(&chunk) {
                Ok(n) => total += n,
                Err(err) => break err,
            }
            if total > 64 << 20 {
                break Errno::NoBufferSpace;
            }
        };
        let qlen = sock.state().write_queue.len();
        let sndbuf = sock.state().inet.buffers.sndbuf;
        let writable_while_full = file.poll(None).contains(PollMask::OUT);
        let reader = std::thread::spawn(move || {
            peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut buf = [0; 64 * 1024];
            let mut read = 0;
            while read < total {
                match peer.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => read += n,
                }
            }
            read
        });
        wait_for(|table| file.poll(table), PollMask::OUT);
        drop(sock);
        assert!(
            err == Errno::WouldBlock && !writable_while_full && qlen <= sndbuf,
            "writes to a socket whose peer does not read must queue no more than its \
             {sndbuf}-byte send buffer, then answer EAGAIN and poll unwritable until the peer \
             reads; refused {err:?}, queued {qlen}, writable {writable_while_full}"
        );
        reader.join().unwrap();
    }

    // A connected socket stays writable, so a reactor watching it for room it
    // never waited on would hear of it again on every turn.
    // @behavior NW-257
    #[test]
    fn a_quiet_connection_leaves_its_waiter_asleep() {
        let (sock, file, _peer) = connected_socket();
        wait_for_a_reactor_turn(&sock);
        let result = crate::net::socket::testing::looks_waiting_to_read(
            |table| file.poll(table),
            Duration::from_millis(200),
        );
        assert_eq!(
            result,
            (2, false),
            "a guest waiting to read a TCP socket whose peer sends nothing and which has nothing \
             left to send must look once as its wait starts and once as it ends, woken by nothing in \
             between; (looks, found) was {result:?}"
        );
    }

    // @behavior RT-381
    #[test]
    fn a_socket_file_never_waits() {
        let (_sock, mut file, _peer) = connected_socket();
        let waits = crate::sched::testing::count_waits();
        let read = crate::sched::testing::within_max_wait(|| file.read(&mut [0; 8]));
        assert_eq!(
            (read, waits.load(std::sync::atomic::Ordering::SeqCst)),
            (Err(Errno::WouldBlock), 0),
            "File::read of a connected socket whose peer sent nothing must answer EAGAIN at \
             once, since WASI's sockets never block"
        );
    }

    // @behavior RT-365
    #[test]
    fn a_guest_socket_keeps_nagles_algorithm() {
        let (sock, _file, _peer) = connected_socket();
        let nodelay = sock
            .state()
            .host
            .as_ref()
            .map(|(stream, _)| stream.nodelay().unwrap());
        assert_eq!(
            nodelay,
            Some(false),
            "a guest's TCP socket connected through the network stack must leave the stream's \
             TCP_NODELAY off, as Linux's tcp_init_sock does, since WASI gives the guest no \
             option to set it"
        );
    }

    #[test]
    fn a_socket_asked_for_tcp_nodelay_gives_it_to_its_host_socket() {
        let (sock, _file, _peer) = connected_socket();
        sock.setsockopt(SockOpt::NoDelay, 1)
            .expect("TCP takes TCP_NODELAY");
        let nodelay = sock
            .state()
            .host
            .as_ref()
            .map(|(stream, _)| stream.nodelay().unwrap());
        assert_eq!(
            (sock.getsockopt(SockOpt::NoDelay), nodelay),
            (Ok(1), Some(true)),
            "a TCP socket asked for TCP_NODELAY must read it back and pass it to the host \
             socket it dialed, so each write leaves without Nagle's delay"
        );
    }

    /// Whether the host socket `sock` dialed sends keepalive probes.
    fn host_keepalive(sock: &TcpSock) -> Option<bool> {
        sock.state()
            .host
            .as_ref()
            .map(|(stream, _)| SockRef::from(&**stream).keepalive().unwrap())
    }

    // @behavior RT-366
    #[test]
    fn a_socket_holds_its_options_and_gives_them_to_the_host_socket() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let addr = listener.local_addr().unwrap();
        let sock = TcpSock::new(Arc::new(HostInet));
        sock.setsockopt(SockOpt::KeepAlive, 1)
            .expect("an unconnected socket takes an option");
        let keepalive = |sock: &TcpSock| sock.getsockopt(SockOpt::KeepAlive).unwrap();
        let before = (keepalive(&sock), host_keepalive(&sock));
        sock.dial(
            addr,
            addr,
            &OpenConnections::new(None),
            &ConnectionBudget::new(None),
        )
        .expect("an uncapped socket connects");
        let at_dial = host_keepalive(&sock);
        sock.setsockopt(SockOpt::KeepAlive, 0)
            .expect("a connected socket takes an option");
        let after = (keepalive(&sock), host_keepalive(&sock));
        assert_eq!(
            (before, at_dial, after),
            ((1, None), Some(true), (0, Some(false))),
            "SO_KEEPALIVE set before a connect must be held by the socket and reach the host \
             stream the network stack dials; set once connected, it must reach that stream at \
             once"
        );
    }

    // @behavior RT-367
    #[test]
    fn a_socket_bounds_its_keepalive_probes_as_linux() {
        let sock = TcpSock::new(Arc::new(HostInet));
        let get = |opt| sock.getsockopt(opt).unwrap();
        let defaults = (
            get(SockOpt::KeepIdle),
            get(SockOpt::KeepIntvl),
            get(SockOpt::KeepCnt),
        );
        let results = [
            sock.setsockopt(SockOpt::KeepIdle, 0),
            sock.setsockopt(SockOpt::KeepIdle, 32768),
            sock.setsockopt(SockOpt::KeepIntvl, 32768),
            sock.setsockopt(SockOpt::KeepCnt, 128),
        ];
        assert_eq!(
            (defaults, results),
            ((7200, 75, 9), [(); 4].map(|()| Err(Errno::InvalidInput))),
            "a socket must read Linux's keepalive defaults and refuse with EINVAL an idle time or \
             interval outside 1 to 32767 and a count outside 1 to 127"
        );
    }

    // @behavior RT-367
    // Windows sets keepalive timing through SIO_KEEPALIVE_VALS, which reads
    // nothing back, so only the hosts that read it witness the dialed values.
    #[cfg(not(windows))]
    #[test]
    fn a_socket_dials_with_the_keepalive_probes_it_was_set() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let addr = listener.local_addr().unwrap();
        let sock = TcpSock::new(Arc::new(HostInet));
        sock.setsockopt(SockOpt::KeepIdle, 30)
            .expect("an idle time Linux takes");
        sock.setsockopt(SockOpt::KeepIntvl, 10)
            .expect("an interval Linux takes");
        sock.setsockopt(SockOpt::KeepCnt, 3)
            .expect("a count Linux takes");
        sock.dial(
            addr,
            addr,
            &OpenConnections::new(None),
            &ConnectionBudget::new(None),
        )
        .expect("an uncapped socket connects");
        let host = sock.state().host.as_ref().map(|(stream, _)| {
            let host = SockRef::from(&**stream);
            (
                host.tcp_keepalive_time().unwrap(),
                host.tcp_keepalive_interval().unwrap(),
                host.tcp_keepalive_retries().unwrap(),
            )
        });
        assert_eq!(
            host,
            Some((Duration::from_secs(30), Duration::from_secs(10), 3)),
            "a socket set to keepalive probes Linux takes must give the host stream it dials \
             those probes"
        );
    }

    // @behavior RT-369
    #[test]
    fn a_socket_holds_its_hop_limit_for_the_host_socket() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let addr = listener.local_addr().unwrap();
        let sock = TcpSock::new(Arc::new(HostInet));
        let host_ttl = |sock: &TcpSock| {
            sock.state()
                .host
                .as_ref()
                .map(|(stream, _)| SockRef::from(&**stream).ttl_v4().unwrap())
        };
        let default = sock.getsockopt(SockOpt::Ttl);
        let results = [
            sock.setsockopt(SockOpt::Ttl, 0),
            sock.setsockopt(SockOpt::Ttl, 256),
        ];
        sock.setsockopt(SockOpt::Ttl, 7)
            .expect("a hop limit Linux takes");
        sock.dial(
            addr,
            addr,
            &OpenConnections::new(None),
            &ConnectionBudget::new(None),
        )
        .expect("an uncapped socket connects");
        let at_dial = host_ttl(&sock);
        sock.setsockopt(SockOpt::Ttl, 9)
            .expect("a connected socket takes a hop limit");
        assert_eq!(
            (
                default,
                results,
                at_dial,
                sock.getsockopt(SockOpt::Ttl),
                host_ttl(&sock)
            ),
            (
                Ok(64),
                [(); 2].map(|()| Err(Errno::InvalidInput)),
                Some(7),
                Ok(9),
                Some(9)
            ),
            "a TCP socket must read Linux's default hop limit rather than the host's, refuse zero \
             and one past 255 with EINVAL, and give the host stream it dials the limit set, at \
             once once connected"
        );
    }

    // @behavior RT-368
    #[test]
    fn a_socket_doubles_its_buffer_sizes_and_holds_its_queues_within_them() {
        let (sock, file, mut peer) = connected_socket();
        let get = |opt| sock.getsockopt(opt).unwrap() as usize;
        let defaults = (get(SockOpt::RcvBuf), get(SockOpt::SndBuf));
        sock.setsockopt(SockOpt::RcvBuf, 10_000_000).unwrap();
        let capped_size = get(SockOpt::RcvBuf);
        sock.setsockopt(SockOpt::SndBuf, 1000).unwrap();
        sock.setsockopt(SockOpt::RcvBuf, 1000).unwrap();
        let set = (get(SockOpt::RcvBuf), get(SockOpt::SndBuf), sock.send_room());
        peer.write_all(&[7; 10_000]).expect("the peer writes");
        wait_for(|table| file.poll(table), PollMask::IN);
        let queue_len = sock.state().receive_queue.len();
        assert_eq!(
            (defaults, capped_size, set, queue_len <= 2304),
            (
                (MAX_SOCKET_BUFFER, MAX_SOCKET_BUFFER),
                MAX_SOCKET_BUFFER,
                (2304, 4608, 4608),
                true
            ),
            "SO_RCVBUF and SO_SNDBUF must double a size as Linux does, within the socket's \
             cap and above Linux's least, and the queues must hold no more than they \
             say; the receive queue held {queue_len}"
        );
    }

    // @behavior RT-385
    #[test]
    fn a_socket_binds_once_and_not_after_its_connect() {
        let any: SocketAddr = "0.0.0.0:0".parse().unwrap();
        let net = loopback(&[], None);
        let fresh = TcpSock::new(Arc::new(HostInet));
        let (first, second) = (fresh.bind(&net, any), fresh.bind(&net, any));
        let ipv6 = TcpSock::new(Arc::new(HostInet)).bind(&net, "[::]:0".parse().unwrap());
        let (connected_sock, _file, _peer) = connected_socket();
        let udp_peer = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let udp = crate::net::UdpSock::new();
        let stack: Arc<dyn Stack> = Arc::new(HostInet);
        let at = udp_peer.local_addr().unwrap();
        udp.dial(
            &stack,
            at,
            at,
            &OpenConnections::new(None),
            &ConnectionBudget::new(None),
        )
        .expect("an uncapped socket connects");
        assert_eq!(
            (
                first,
                second,
                ipv6,
                connected_sock.bind(&net, any),
                udp.bind(&net, any)
            ),
            (
                Ok(()),
                Err(Errno::InvalidInput),
                Err(Errno::AddressFamilyNotSupported),
                Err(Errno::InvalidInput),
                Err(Errno::InvalidInput)
            ),
            "a socket's bind must take its own end once, answer EINVAL to a second bind and to a \
             bind after a TCP or UDP connect bound it, and EAFNOSUPPORT to IPv6, as Linux's \
             inet_bind"
        );
    }

    // @behavior RT-386
    #[test]
    fn a_failed_connect_gives_back_a_port_its_bind_did_not_name() {
        // A privileged port no test can bind, so every connect to it is
        // refused and no other socket is handed it meanwhile.
        let closed_addr = SocketAddr::from(([127, 0, 0, 1], 1));
        let net = loopback(&[], None);
        let failed_after = |own: &str| {
            let sock = TcpSock::new(Arc::new(HostInet));
            sock.bind(&net, own.parse().unwrap())
                .expect("a fresh socket binds");
            sock.dial(
                closed_addr,
                closed_addr,
                &OpenConnections::new(None),
                &ConnectionBudget::new(None),
            )
            .expect("an uncapped socket connects");
            let file = sock_alloc_file(sock.clone(), &Arc::default());
            wait_for(|table| file.poll(table), PollMask::ERR);
            sock.bind(&net, "0.0.0.0:0".parse().unwrap())
        };
        assert_eq!(
            (failed_after("0.0.0.0:0"), failed_after("127.0.0.1:40000")),
            (Ok(()), Err(Errno::InvalidInput)),
            "a TCP socket bound to port 0 must bind again once its connect to a closed port fails, \
             and one bound to a named port must still answer EINVAL, as tcp_set_state puts the \
             port on TCP_CLOSE unless SOCK_BINDPORT_LOCK keeps it"
        );
    }

    // @behavior RT-390
    #[test]
    fn a_port_one_socket_holds_is_no_other_sockets() {
        let net = loopback(&[], None);
        let socket = || TcpSock::new(Arc::new(HostInet));
        let (holder, free, again) = (socket(), socket(), socket());
        let answers = (
            holder.bind(&net, "0.0.0.0:32768".parse().unwrap()),
            free.bind(&net, "0.0.0.0:0".parse().unwrap()),
            again.bind(&net, "0.0.0.0:32768".parse().unwrap()),
        );
        let free_port = free.getname(false).unwrap().port();
        drop(holder);
        assert_eq!(
            (
                answers,
                free_port,
                again.bind(&net, "0.0.0.0:32768".parse().unwrap())
            ),
            ((Ok(()), Ok(()), Err(Errno::AddressInUse)), 32769, Ok(())),
            "a TCP socket's bind must pass over a port another socket holds for port 0, answer \
             EADDRINUSE to it by name, and take it once the holder is gone, as \
             inet_csk_get_port finds a bucket taken"
        );
    }

    // @behavior OB-062
    // @behavior OB-063
    #[test]
    fn a_guests_connect_closes_its_span_as_it_settles() {
        use crate::trace::testing::first_exit;
        use crate::trace::{EXCEPTION, Recorder, TraceBuffer};
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let open_addr = listener.local_addr().unwrap();
        // A privileged port no test can bind, so the connect is refused.
        let closed_addr = SocketAddr::from(([127, 0, 0, 1], 1));
        let net = loopback(&[open_addr.port(), closed_addr.port()], None);
        let exit_of = |to: SocketAddr| {
            let buffer = Arc::new(TraceBuffer::new());
            let recorder: Arc<dyn Recorder> = buffer.clone();
            crate::sched::run_task(None, None, Some(recorder), || {
                let sock = TcpSock::new(Arc::new(HostInet));
                proto_connect(&net, &sock, to).expect("the ruleset admits the address");
                let file = sock_alloc_file(sock.clone(), &Arc::default());
                let start = std::time::Instant::now();
                while sock.state().phase == Phase::Connecting
                    && start.elapsed() < crate::sched::testing::MAX_WAIT
                {
                    file.poll(None);
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            let events = buffer.finish().events;
            first_exit(&events, "net:connect").map(|exit| exit.payload.clone())
        };
        let real_address =
            |to: SocketAddr| (Key::Borrowed("real_address"), Value::text(to.to_string()));
        let expected = vec![
            real_address(closed_addr),
            (EXCEPTION, Value::errno_exception(&Errno::ConnectionRefused)),
        ];
        assert_eq!(
            (exit_of(open_addr), exit_of(closed_addr)),
            (Some(vec![real_address(open_addr)]), Some(expected)),
            "a guest's TCP connect must close its net:connect span as the connect settles, with \
             the real address it dialed: with no exception once connected, and with ECONNREFUSED \
             once refused"
        );
    }

    // @behavior RT-389
    #[test]
    fn a_connect_refused_for_a_full_count_or_by_the_ruleset_gives_back_its_port() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let at = listener.local_addr().unwrap();
        let refused_after = |net: &Invocation, to: SocketAddr| {
            let sock = TcpSock::new(Arc::new(HostInet));
            let result = proto_connect(net, &sock, to);
            (result, sock.bind(net, "0.0.0.0:0".parse().unwrap()))
        };
        let full_net = loopback(&[at.port()], Some(0));
        let filtered_net = loopback(&[at.port()], None);
        assert_eq!(
            (
                refused_after(&full_net, at),
                refused_after(&filtered_net, SocketAddr::from(([127, 0, 0, 1], 1)))
            ),
            (
                (Err(Errno::WouldBlock), Ok(())),
                (Err(Errno::PermissionDenied), Ok(()))
            ),
            "a TCP socket's connect under a full open connection count, and one to a destination \
             the ruleset refuses, must answer EAGAIN and EACCES and give back the port it held, \
             so a bind to port 0 then succeeds, as tcp_v4_connect's failure puts the port it \
             hashed"
        );
    }

    // @behavior RT-384
    #[test]
    fn a_socket_polls_writable_once_its_room_is_half_what_it_queued() {
        let (sock, file, _peer) = connected_socket();
        sock.setsockopt(SockOpt::SndBuf, 1000).unwrap();
        // A reactor event fetched before a deregister can still pump the
        // queue, so the host socket goes, leaving nowhere to move bytes.
        let polled_with = |qlen: usize| {
            let mut state = sock.state();
            if let Some((mut stream, registration)) = state.host.take() {
                registration.deregister(&mut *stream);
            }
            state.write_queue.purge();
            state.write_queue.push(&vec![0; qlen]);
            drop(state);
            file.poll(None).contains(PollMask::OUT)
        };
        assert_eq!(
            (polled_with(3072), polled_with(3073)),
            (true, false),
            "a TCP socket whose send buffer reads 4608 must poll writable with 3072 bytes queued, \
             its room then half of them, and not with 3073, as __sk_stream_is_writeable asks"
        );
    }

    // @behavior RT-342
    #[test]
    fn a_socket_connects_without_blocking_and_its_poll_wakes() {
        let (sock, _file, _peer) = connected_socket();
        assert_eq!(
            sock.take_connect_outcome(),
            Ok(()),
            "a non-blocking connect to a listening peer must settle as connected once the \
             socket's poll finds it writable"
        );
    }

    // @behavior RT-356
    #[test]
    fn a_connected_socket_asked_to_connect_again_answers_eisconn() {
        let (sock, _file, _peer) = connected_socket();
        sock.take_connect_outcome().expect("the socket connected");
        let addr = sock.getname(true).expect("a connected socket has a peer");
        let (was_reset, _reset_file) = reset_socket();
        // The ruleset admits the peer only, under a cap already spent.
        let net = loopback(&[addr.port()], Some(0));
        let other_addr = SocketAddr::from(([127, 0, 0, 1], 1));
        let again = |sock: &TcpSock, to| proto_connect(&net, sock, to);
        assert_eq!(
            [
                again(&sock, addr),
                again(&was_reset, addr),
                again(&sock, other_addr)
            ],
            [
                Err(Errno::AlreadyConnected),
                Err(Errno::AlreadyConnected),
                Err(Errno::AlreadyConnected)
            ],
            "a TCP socket's connect on a connected socket, and on one connected then reset, must \
             answer EISCONN, as __inet_stream_connect does, before the ruleset judges the \
             destination or the connection caps are asked"
        );
    }

    // @behavior RT-364
    #[test]
    fn a_socket_whose_connect_failed_answers_the_failure_then_connects_afresh() {
        let refused_at = SocketAddr::from(([127, 0, 0, 1], 1));
        // One charge, which the failed socket still holds, so connecting
        // afresh must reuse it rather than ask the full cap for another.
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let open_at = listener.local_addr().unwrap();
        let net = loopback(&[refused_at.port(), open_at.port()], Some(1));
        let sock = TcpSock::new(Arc::new(HostInet));
        proto_connect(&net, &sock, refused_at).expect("a socket under a cap of one connects");
        let file = sock_alloc_file(sock.clone(), &Arc::default());
        wait_for(|table| file.poll(table), PollMask::ERR);
        let connect = || proto_connect(&net, &sock, open_at);
        let message = "a TCP socket's connect after its connect was refused must answer \
                       ECONNREFUSED and dial nothing, then connect afresh under a cap of one, on \
                       the charge it holds, with none of the failure left, as Linux disconnects a \
                       failed socket";
        let tries = (connect(), connect());
        assert_eq!(tries, (Err(Errno::ConnectionRefused), Ok(())), "{message}");
        listener
            .accept()
            .expect("the listener accepts the fresh connect");
        wait_for(|table| file.poll(table), PollMask::OUT);
        assert_eq!(
            (
                sock.take_connect_outcome(),
                file.poll(None).contains(PollMask::ERR)
            ),
            (Ok(()), false),
            "{message}"
        );
    }

    // @behavior RT-388
    #[test]
    fn a_socket_whose_connect_failed_takes_a_fresh_virtual_port() {
        let closed_addr = SocketAddr::from(([127, 0, 0, 1], 1));
        let sock = TcpSock::new(Arc::new(HostInet));
        let file = sock_alloc_file(sock.clone(), &Arc::default());
        let ports = BindHash::new();
        // The port is held before the dial, as a connect holds it.
        sock.hash_connect(&ports).expect("a port is free");
        let before = sock.getname(false).unwrap().port();
        sock.dial(
            closed_addr,
            closed_addr,
            &OpenConnections::new(None),
            &ConnectionBudget::new(None),
        )
        .expect("an uncapped socket connects");
        wait_for(|table| file.poll(table), PollMask::ERR);
        let outcome = sock.take_connect_outcome();
        let port_after_failure = sock.getname(false).unwrap().port();
        sock.hash_connect(&ports).expect("a port is free");
        assert_eq!(
            (
                outcome,
                before,
                port_after_failure,
                sock.getname(false).unwrap().port()
            ),
            (Err(Errno::ConnectionRefused), 32768, 32768, 32769),
            "a TCP socket whose connect failed must read its old virtual port until it connects \
             again, then take a fresh one, as a hash connect picks a port once __inet_put_port \
             cleared inet_num"
        );
    }

    // @behavior RT-343
    #[test]
    fn a_socket_reads_what_its_peer_sent_then_the_end() {
        let (_sock, mut file, mut peer) = connected_socket();
        let mut buf = [0; 8];
        let before = file.read(&mut buf);
        peer.write_all(b"hello").unwrap();
        drop(peer);
        let mut bytes = Vec::new();
        loop {
            wait_for(|table| file.poll(table), PollMask::IN);
            match file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => bytes.extend_from_slice(&buf[..n]),
                Err(err) => panic!("a read the poll found ready answered {err:?}"),
            }
        }
        assert_eq!(
            (before, bytes),
            (Err(Errno::WouldBlock), b"hello".to_vec()),
            "File::read of a socket file must answer EAGAIN before anything arrived, then the \
             peer's bytes, then zero once it closed"
        );
    }

    // @behavior RT-351
    #[test]
    fn a_reset_reads_as_an_error_its_poll_reports() {
        let (_sock, mut file, peer) = connected_socket();
        file.write(b"unread").unwrap();
        // A close with bytes unread sends a reset, as Linux's `tcp_close` does.
        wait_until_arrived(&peer);
        drop(peer);
        wait_for(|table| file.poll(table), PollMask::ERR);
        assert_eq!(
            file.read(&mut [0; 8]),
            Err(Errno::ConnectionReset),
            "a socket file's poll after the peer reset must find ERR, as tcp_poll reads sk_err, \
             and its read must answer ECONNRESET"
        );
    }

    /// A socket file whose peer reset it, as a close with bytes unread does.
    fn reset_socket() -> (Arc<TcpSock>, File) {
        let (sock, mut file, peer) = connected_socket();
        file.write(b"unread").unwrap();
        wait_until_arrived(&peer);
        drop(peer);
        wait_for(|table| file.poll(table), PollMask::ERR);
        (sock, file)
    }

    // @behavior RT-357
    #[test]
    fn a_reset_socket_answers_its_error_once_then_as_closed() {
        let (_sock, mut file) = reset_socket();
        let mut buf = [0; 8];
        assert_eq!(
            (file.read(&mut buf), file.read(&mut buf), file.write(b"x")),
            (Err(Errno::ConnectionReset), Ok(0), Err(Errno::BrokenPipe)),
            "File::read of a reset socket must answer ECONNRESET once and then zero, and \
             File::write then EPIPE, as sock_error clears sk_err"
        );
    }

    // Windows discards what arrived once the peer resets.
    // @behavior RT-466
    #[cfg(not(windows))]
    #[test]
    fn what_arrived_past_the_receive_buffer_reads_after_a_reset() {
        let (sock, mut file, mut peer) = connected_socket();
        sock.setsockopt(SockOpt::RcvBuf, 4096).unwrap();
        file.write(b"unread").unwrap();
        wait_until_arrived(&peer);
        let data = (0..=250u8).cycle().take(32 * 1024).collect::<Vec<_>>();
        peer.write_all(&data).unwrap();
        crate::sched::testing::wait_until("what the peer sent arrived", || {
            let state = sock.state();
            let (stream, _) = state.host.as_ref().unwrap();
            let left = stream.peek(&mut vec![0; data.len()]).unwrap_or(0);
            state.receive_queue.len() + left == data.len()
        });
        drop(peer);
        let mut write = Ok(0);
        crate::sched::testing::wait_until("a write refused", || {
            write = file.write(b"x");
            !matches!(write, Ok(_) | Err(Errno::WouldBlock))
        });
        let ttl = sock.setsockopt(SockOpt::Ttl, 9);
        let (mut bytes, mut buf) = (Vec::new(), [0; 1024]);
        while let Ok(n @ 1..) = file.read(&mut buf) {
            bytes.extend_from_slice(&buf[..n]);
        }
        assert!(
            bytes == data && ttl == Ok(()) && sock.state().host.is_none(),
            "a socket reset with more arrived than its receive buffer holds must read all of it \
             past a write that met the reset, still take its options as a closed socket does, \
             and then let its host socket go; read {} of {} bytes, options answered {ttl:?}",
            bytes.len(),
            data.len()
        );
    }

    /// A socket file whose peer sent its FIN, which the socket read, then
    /// reset it, as a close with bytes unread does.
    fn socket_reset_past_its_end() -> File {
        let (_sock, mut file, peer) = connected_socket();
        file.write(b"unread").unwrap();
        peer.shutdown(Shutdown::Write).unwrap();
        wait_for(|table| file.poll(table), PollMask::IN);
        wait_until_arrived(&peer);
        drop(peer);
        file
    }

    // @behavior RT-376
    #[test]
    fn a_socket_its_peer_ended_reads_the_end_then_a_write_answers_the_reset() {
        let mut file = socket_reset_past_its_end();
        let read = file.read(&mut [0; 8]);
        let start = std::time::Instant::now();
        let write = loop {
            match file.write(b"x") {
                Ok(_) | Err(Errno::WouldBlock)
                    if start.elapsed() < crate::sched::testing::MAX_WAIT =>
                {
                    std::thread::sleep(Duration::from_millis(1));
                }
                result => break result,
            }
        };
        assert!(
            read == Ok(0) && write.is_err(),
            "a socket whose peer sent its FIN, then reset it, must answer File::read zero ahead \
             of the failure, as SOCK_DONE stops tcp_recvmsg before sk_err, and a File::write \
             the failure once the reset arrived; got {read:?} and {write:?}"
        );
    }

    // mio reports a closed side only as a best effort, and Windows' AFD
    // reports nothing past a read side's end, so only the other hosts tell
    // of the reset before a write.
    // @behavior RT-376
    #[cfg(not(windows))]
    #[test]
    fn a_socket_reset_past_its_end_polls_err_before_any_write() {
        let mut file = socket_reset_past_its_end();
        wait_for(|table| file.poll(table), PollMask::ERR);
        let mut buf = [0; 8];
        let (read, write) = (file.read(&mut buf), file.write(b"x"));
        assert!(
            read == Ok(0) && write.is_err(),
            "a socket whose peer sent its FIN, then reset it, must poll ERR before any write \
             where the host reports the reset, then answer File::read zero and File::write the \
             failure; got {read:?} and {write:?}"
        );
    }

    // A host may tell of a reset only through its event, its socket holding
    // no pending error: the hang-up alone ends the socket.
    // @behavior RT-376
    #[test]
    fn a_hang_up_past_the_peers_end_fails_a_socket_its_host_holds_no_error_for() {
        let (sock, mut file, peer) = connected_socket();
        peer.shutdown(Shutdown::Write).unwrap();
        wait_for(|table| file.poll(table), PollMask::IN);
        sock.on_event(PollMask::HUP);
        let mask = file.poll(None);
        let mut buf = [0; 8];
        let (read, write) = (file.read(&mut buf), file.write(b"x"));
        assert_eq!(
            (mask.contains(PollMask::ERR), read, write),
            (true, Ok(0), Err(Errno::BrokenPipe)),
            "a socket whose peer's FIN was read, then an event reported a hang-up its host \
             socket holds no error for, must poll ERR, read zero, and answer File::write EPIPE, \
             as tcp_reset sets sk_err in TCP_CLOSE_WAIT"
        );
        drop(peer);
    }

    // @behavior RT-377
    #[test]
    fn a_socket_shut_down_while_it_connects_disconnects() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let sock = dial(listener.local_addr().unwrap());
        // Let the reactor settle the loopback connect first, as it does on the
        // host's writable event, then hold it connecting: the listener never
        // accepts nor sends, so no later event settles it again before the
        // shutdown meets a connect under way.
        crate::sched::testing::wait_until("the reactor settling the loopback connect", || {
            !sock.is_connecting()
        });
        sock.state().phase = Phase::Connecting;
        let shut = sock.shutdown(Shutdown::Both);
        let errored = sock.poll(None).contains(PollMask::ERR);
        let (first, second) = (sock.take_connect_outcome(), sock.take_connect_outcome());
        let (shutdowns, has_charge) = {
            let state = sock.state();
            (
                (state.inet.rcv_shutdown, state.inet.send_shutdown),
                state.inet.charge.is_some(),
            )
        };
        assert_eq!(
            (shut, errored, first, second, shutdowns, has_charge),
            (
                Ok(()),
                true,
                Err(Errno::ConnectionReset),
                Err(Errno::NotConnected),
                (false, false),
                true
            ),
            "a shutdown of a socket still connecting must answer success and leave it \
             unconnected with ECONNRESET pending, its poll showing ERR, so finishing the connect \
             answers ECONNRESET once and then ENOTCONN, mark neither side, and keep its charge \
             until released, as inet_shutdown disconnects a socket in TCP_SYN_SENT and \
             tcp_disconnect sets sk_err"
        );
    }

    // @behavior OB-080
    #[test]
    fn a_connect_the_guest_gives_up_closes_its_span_as_it_gives_up() {
        use crate::trace::testing::first_exit;
        use crate::trace::{EXCEPTION, FORCED_EXIT, Recorder, TraceBuffer};
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let exit_of = |give_up: fn(&TcpSock)| {
            let sock = dial(listener.local_addr().unwrap());
            crate::sched::testing::wait_until("the reactor settling the loopback connect", || {
                !sock.is_connecting()
            });
            let buffer = Arc::new(TraceBuffer::new());
            let recorder: Arc<dyn Recorder> = buffer.clone();
            crate::sched::run_task(None, None, Some(recorder), || {
                // Held connecting, as a socket shut down mid-connect is, its span open.
                let mut state = sock.state();
                state.phase = Phase::Connecting;
                state.connect_span = Span::enter("net:connect", &[]).map(Span::detach);
                drop(state);
                give_up(&sock);
                buffer.enter("after", None, &[]);
                buffer.finish().events
            })
            .0
        };
        // The exit the trace holds before the entry the test opens after giving up.
        let given_up = |events: Vec<crate::trace::Event>| {
            first_exit(
                events.iter().take_while(|e| e.name != "after"),
                "net:connect",
            )
            .map(|exit| exit.payload.clone())
        };
        let reset = vec![(EXCEPTION, Value::errno_exception(&Errno::ConnectionReset))];
        assert_eq!(
            (
                given_up(exit_of(|sock| {
                    sock.shutdown(Shutdown::Both)
                        .expect("a connecting socket shuts down");
                })),
                given_up(exit_of(|sock| sock.release())),
            ),
            (Some(reset), Some(FORCED_EXIT.to_vec())),
            "a guest's TCP connect still under way must close its net:connect span as the guest \
             gives it up: with ECONNRESET as the shutdown sets it, and as forced as the socket \
             is closed"
        );
    }

    /// Write to `file` until the socket and the host take no more, answering
    /// how many bytes it took.
    fn fill(file: &mut File) -> usize {
        let mut total = 0;
        loop {
            match file.write(&[7; 16 * 1024]) {
                Ok(n) => total += n,
                Err(Errno::WouldBlock) => return total,
                Err(err) => panic!("a connected socket takes bytes until full: {err:?}"),
            }
        }
    }

    // @behavior RT-378
    #[test]
    fn a_released_socket_sends_what_it_queued_then_its_fin() {
        let (sock, mut file, mut peer) = connected_socket();
        peer.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let total = fill(&mut file);
        // Nothing but the socket itself holds it once its file is gone.
        drop((sock, file));
        let mut buf = Vec::new();
        let read = peer.read_to_end(&mut buf).map(|_| buf.len());
        assert_eq!(
            read.ok(),
            Some(total),
            "a socket file dropped with bytes still queued must send every one of the {total} \
             bytes it took, then its FIN, as __tcp_close sends what is queued"
        );
    }

    /// Read `peer` until its stream ends, answering how much came and the
    /// failure that ended it, none for a FIN.
    fn read_out(peer: &mut std::net::TcpStream) -> (usize, Option<io::ErrorKind>) {
        let (mut total, mut chunk) = (0, vec![0; 64 * 1024]);
        loop {
            match peer.read(&mut chunk) {
                Ok(0) => return (total, None),
                Ok(n) => total += n,
                Err(err) => return (total, Some(err.kind())),
            }
        }
    }

    /// More than a host's two ends of a connection ever hold unread, so a
    /// socket with as much queued never drains.
    const PAST_THE_HOSTS_BUFFERS: usize = 32 * 1024 * 1024;

    /// How much `peer` reads, and how its stream ends, once the socket let its
    /// connection go, none for a FIN. macOS may drop a reset meeting a full
    /// window, and answers one to whatever the peer sends next, so a silent
    /// peer sends on.
    fn read_reset(peer: &mut std::net::TcpStream) -> (usize, Option<io::ErrorKind>) {
        let _ = peer.set_read_timeout(Some(Duration::from_millis(20)));
        let start = Instant::now();
        let mut total = 0;
        loop {
            let (more, kind) = read_out(peer);
            total += more;
            match kind {
                Some(io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut)
                    if start.elapsed() < crate::sched::testing::MAX_WAIT =>
                {
                    let _ = peer.write(b"?");
                }
                kind => return (total, kind),
            }
        }
    }

    // @behavior RT-469
    #[test]
    fn a_released_socket_past_its_deadline_resets_and_lets_go() {
        let (sock, mut file, mut peer) = connected_socket();
        fill(&mut file);
        let untaken = vec![7; PAST_THE_HOSTS_BUFFERS];
        sock.state().write_queue.push(&untaken);
        drop(file);
        // The host may still take some, which moves the deadline on, so each
        // look sets it again until a turn finds nothing taken.
        let let_go = crate::sched::testing::holds_within_max_wait(|| {
            let mut state = sock.state();
            let State { host, orphan, .. } = &mut *state;
            if let (Some((_, registration)), Some(orphan)) = (host, orphan) {
                let now = Instant::now();
                orphan.timer = registration.repoll_at(now, sock.this.clone());
                orphan.deadline = now;
            }
            state.orphan.is_none()
        });
        assert_eq!(
            (let_go, read_reset(&mut peer).1),
            (true, Some(io::ErrorKind::ConnectionReset)),
            "a socket released with bytes its peer never took must, once its deadline passes, \
             let go and reset the connection, so the peer reads a reset and not a clean end"
        );
    }

    // @behavior RT-469
    #[test]
    fn a_byte_taken_starts_a_released_sockets_span_again() {
        let (sock, mut file, _peer) = connected_socket();
        fill(&mut file);
        let mut state = sock.state();
        sock.orphan(&mut state);
        let qlen = state.write_queue.len();
        state.orphan.as_mut().unwrap().deadline = Instant::now();
        let stalled = sock.has_timed_out(&mut state, qlen);
        let taken = sock.has_timed_out(&mut state, qlen + 1);
        let after = sock.has_timed_out(&mut state, qlen);
        let orphan = state.orphan.take();
        drop(state);
        drop(orphan);
        assert_eq!(
            (stalled, taken, after),
            (true, false, false),
            "a released socket past its deadline must be given up while its peer takes nothing, \
             and have its whole span again once the peer takes a byte"
        );
    }

    // @behavior NW-307
    #[test]
    fn a_byte_taken_past_the_invocation_moves_no_deadline() {
        let orphans = OpenConnections::new(Some(1));
        let (sock, mut file, mut peer) = connected_socket();
        let total = fill(&mut file) + PAST_THE_HOSTS_BUFFERS;
        sock.state()
            .write_queue
            .push(&vec![7; PAST_THE_HOSTS_BUFFERS]);
        drop(file);
        let deadline_of = |state: &State| state.orphan.as_ref().map(|orphan| orphan.deadline);
        let before = Instant::now();
        sock.exit_within(&orphans);
        let mut state = sock.state();
        let has_whole_span = deadline_of(&state) >= Some(before + TCP_ORPHAN_TIMEOUT);
        state.orphan.as_mut().unwrap().deadline = Instant::now();
        let qlen = state.write_queue.len();
        let is_given_up = sock.has_timed_out(&mut state, qlen + 1);
        drop(state);
        // The first room the peer makes may let the host take all the rest at
        // once, which ends the stream whole; short of that it reads a reset.
        let (read, kind) = read_reset(&mut peer);
        let missing = kind.is_none().then(|| total - read);
        let given_back = crate::sched::testing::holds_within_max_wait(|| {
            try_charge_each(vec![orphans.clone()]).is_some()
        });
        assert_eq!(
            (has_whole_span, is_given_up, given_back),
            (true, true, true),
            "a connection still sending past its Invocation must have one span from the \
             Invocation's end, and give its place back however much its peer goes on taking"
        );
        assert!(
            matches!(
                (kind, missing),
                (Some(io::ErrorKind::ConnectionReset), None) | (None, Some(0))
            ),
            "a peer whose connection was given up must read a reset unless it has every byte, \
             read {kind:?} with {missing:?} of {total} bytes missing"
        );
    }

    // @behavior NW-164
    #[test]
    fn an_invocations_end_resets_a_socket_holding_bytes_unread() {
        let (sock, file, mut peer) = connected_socket();
        peer.write_all(b"unread").unwrap();
        wait_for(|table| file.poll(table), PollMask::IN);
        sock.exit();
        assert_eq!(
            read_out(&mut peer),
            (0, Some(io::ErrorKind::ConnectionReset)),
            "an Invocation ending with bytes its guest never read must reset the connection, as \
             a process's exit closes its sockets"
        );
    }

    // @behavior NW-305
    #[test]
    fn a_socket_past_what_the_process_sends_on_resets_at_the_invocations_end() {
        let orphans = OpenConnections::new(Some(1));
        let full = || {
            let (sock, mut file, peer) = connected_socket();
            let total = fill(&mut file) + PAST_THE_HOSTS_BUFFERS;
            let mut state = sock.state();
            state.write_queue.push(&vec![7; PAST_THE_HOSTS_BUFFERS]);
            drop(state);
            (sock, file, peer, total)
        };
        let (first, _first_file, mut first_peer, total) = full();
        let (second, _second_file, mut second_peer, _) = full();
        first.exit_within(&orphans);
        second.exit_within(&orphans);
        let (_, err) = read_reset(&mut second_peer);
        let whole = read_out(&mut first_peer);
        let given_back = crate::sched::testing::holds_within_max_wait(|| {
            try_charge_each(vec![orphans.clone()]).is_some()
        });
        assert_eq!(
            (err, whole, given_back),
            (Some(io::ErrorKind::ConnectionReset), (total, None), true),
            "with room to send on past one Invocation, the first to end must have its peer read \
             all {total} bytes, the second its peer a reset, and the room come back once the first \
             closes"
        );
    }

    // @behavior NW-022
    #[test]
    fn a_socket_still_sending_past_its_invocation_keeps_its_place() {
        let process = OpenConnections::new(Some(1));
        let is_full = || try_charge_each(vec![process.clone()]).is_none();
        let (sock, mut file, mut peer) = connected_socket();
        fill(&mut file);
        let mut state = sock.state();
        state.write_queue.push(&vec![7; PAST_THE_HOSTS_BUFFERS]);
        state.inet.charge = try_charge_each(vec![process.clone()]).map(Arc::new);
        drop(state);
        sock.exit_within(&OpenConnections::new(None));
        let full = is_full();
        read_out(&mut peer);
        let given_back = crate::sched::testing::holds_within_max_wait(|| !is_full());
        assert_eq!(
            (full, given_back),
            (true, true),
            "a connection still sending as its Invocation ends must count against the process's \
             open connection limit until its peer read every byte, then give its place back"
        );
    }

    // @behavior RT-379
    #[test]
    fn a_released_socket_the_peer_sends_to_resets_and_lets_go() {
        let (sock, _file, mut peer) = connected_socket();
        peer.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        // Released with a byte still queued, as an orphan holds itself, and
        // the peer's bytes already in: the host would answer them a reset.
        {
            let mut state = sock.state();
            sock.orphan(&mut state);
            state.write_queue.push(&[7]);
            state.receive_queue.push(b"after the close");
        }
        sock.pump_and_wake(sock.state());
        let state = {
            let state = sock.state();
            (state.orphan.is_some(), state.host.is_some(), state.fin_sent)
        };
        // The queued byte may reach the peer before the reset does.
        let read = loop {
            match peer.read(&mut [0; 8]) {
                Ok(0) => break Ok(0),
                Ok(_) => continue,
                Err(err) => break Err(err.kind()),
            }
        };
        assert_eq!(
            (state, read),
            ((false, false, false), Err(io::ErrorKind::ConnectionReset)),
            "a released socket its peer sends to must reset the connection with no clean end \
             before it, so the peer reads a reset, and let go of itself, bytes still queued or \
             not, as Linux resets data arriving after __tcp_close"
        );
    }

    // @behavior RT-379
    #[test]
    fn a_socket_released_with_bytes_unread_resets_its_connection() {
        let (_sock, file, mut peer) = connected_socket();
        peer.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        peer.write_all(b"unread").unwrap();
        wait_for(|table| file.poll(table), PollMask::IN);
        drop(file);
        let read = peer.read(&mut [0; 8]).map_err(|err| err.kind());
        assert_eq!(
            read,
            Err(io::ErrorKind::ConnectionReset),
            "a socket file dropped with bytes it never read must reset its connection, as \
             __tcp_close sends a reset when unread data is thrown away"
        );
    }

    // @behavior RT-358
    #[test]
    fn a_reset_or_refused_socket_polls_hung_up() {
        let addr = SocketAddr::from(([127, 0, 0, 1], 1));
        let refused_file = sock_alloc_file(dial(addr), &Arc::default());
        wait_for(|table| refused_file.poll(table), PollMask::ERR);
        let every = PollMask::IN | PollMask::OUT | PollMask::ERR | PollMask::HUP;
        assert_eq!(
            (reset_socket().1.poll(None), refused_file.poll(None)),
            (every, every),
            "a socket file whose peer reset it, and one whose connect was refused, must each \
             poll IN, OUT, ERR, and HUP, as tcp_poll answers TCP_CLOSE"
        );
    }

    // @behavior RT-359
    #[test]
    fn a_shut_down_reading_side_reads_what_arrived() {
        let (sock, mut file, mut peer) = connected_socket();
        peer.write_all(b"queued").unwrap();
        wait_for(|table| file.poll(table), PollMask::IN);
        sock.shutdown(Shutdown::Read)
            .expect("a connected socket shuts down");
        let mut buf = [0; 16];
        let first = file.read(&mut buf).map(|n| buf[..n].to_vec());
        assert_eq!(
            (first, file.read(&mut buf)),
            (Ok(b"queued".to_vec()), Ok(0)),
            "a socket's read after shutting its reading side down must still read the bytes \
             that arrived, then zero"
        );
    }

    // @behavior RT-360
    #[test]
    fn a_zero_byte_read_of_a_tcp_socket_answers_zero() {
        let (_sock, mut file, _peer) = connected_socket();
        assert_eq!(
            file.read(&mut []),
            Ok(0),
            "File::read of zero bytes from a connected socket with nothing queued must answer \
             zero, as sock_read_iter does, not EAGAIN"
        );
    }

    // @behavior RT-344
    #[test]
    fn a_socket_sends_what_it_was_handed_then_its_fin() {
        let (sock, mut file, mut peer) = connected_socket();
        assert_eq!(
            file.write(b"ping"),
            Ok(4),
            "a connected socket takes the bytes"
        );
        sock.shutdown(Shutdown::Write)
            .expect("a connected socket shuts down");
        peer.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut bytes = Vec::new();
        peer.read_to_end(&mut bytes)
            .expect("the peer reads until the end");
        assert_eq!(
            bytes,
            b"ping".to_vec(),
            "a peer of a socket written then shut down for writing must read the bytes, then \
             the end"
        );
    }

    // @behavior RT-402
    #[test]
    fn a_socket_both_ends_finished_stands_closed() {
        let (sock, mut file, mut peer) = connected_socket();
        sock.shutdown(Shutdown::Write)
            .expect("a connected socket shuts down");
        peer.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        peer.read_to_end(&mut Vec::new())
            .expect("the peer reads the socket's end");
        drop(peer);
        wait_for(|table| file.poll(table), PollMask::HUP);
        assert_eq!(
            (
                sock.shutdown(Shutdown::Read),
                sock.shutdown(Shutdown::Write),
                sock.getname(true),
                file.read(&mut [0; 8]),
            ),
            (
                Err(Errno::NotConnected),
                Err(Errno::NotConnected),
                Err(Errno::NotConnected),
                Ok(0),
            ),
            "a TCP socket that sent its FIN and read its peer's must answer ENOTCONN to a \
             shutdown and to its peer's name, and zero to a read, as inet_shutdown and \
             inet_getname answer one tcp_done left in TCP_CLOSE"
        );
    }

    // @behavior RT-345
    #[test]
    fn a_refused_connect_answers_econnrefused() {
        let sock = dial(SocketAddr::from(([127, 0, 0, 1], 1)));
        let file = sock_alloc_file(sock.clone(), &Arc::default());
        wait_for(|table| file.poll(table), PollMask::OUT);
        assert_eq!(
            sock.take_connect_outcome(),
            Err(Errno::ConnectionRefused),
            "a non-blocking connect to a port no peer listens on must settle as ECONNREFUSED"
        );
    }

    // @behavior RT-346
    #[test]
    fn dropping_the_socket_file_releases_the_host_socket() {
        let (_sock, file, mut peer) = connected_socket();
        drop(file);
        peer.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut rest = Vec::new();
        assert!(
            peer.read_to_end(&mut rest).is_ok_and(|n| n == 0),
            "the peer of a socket whose file was dropped must read the end"
        );
    }
}
