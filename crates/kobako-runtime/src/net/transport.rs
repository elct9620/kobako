//! The TCP link under an HTTP request: the connector that reaches the one
//! authority a request named, and the connection it opened. The connector
//! dials through a TCP socket of the Invocation's own, as an egress proxy
//! dials through the kernel, so its upstream passes the socket layer's
//! filter, holds a virtual port, and queues within its buffers, as a guest's
//! socket does.

use std::cell::Cell;
use std::fmt;
use std::future::poll_fn;
use std::io;
use std::net::{IpAddr, Shutdown, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll, ready};
use std::time::Instant;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use super::connections::{ConnectionBudget, ConnectionCharge};
use super::http::HttpError;
use super::lookup::{NameLookup, Resolver};
use super::namespace::TcpSockets;
use super::socket::{BindHash, Destination};
use super::task::PollBudget;
use super::trace::trace_deny_access_under;
use super::{Namespace, ProtoOps, SockOpt, Stack, TcpSock};
use crate::Errno;
use crate::egress::{DenyReason, Host, Protocol, Ruleset};
use crate::errno::CarriedErrno;
use crate::trace::SpanId;
use crate::wait::WaitQueueHead;

/// The only dialer the outbound seam has: it reaches the one authority the
/// request named, resolving a name on the host and dialing each real address
/// in turn through a socket the ruleset filters.
pub struct Connector {
    port: u16,
    /// Each must admit an address for it to be dialed.
    rulesets: Vec<Ruleset>,
    stack: Arc<dyn Stack>,
    /// Where the dial goes.
    target: Target,
    ports: Arc<BindHash>,
    tcp_sockets: Arc<TcpSockets>,
    /// The request's charge, which a lookup of the authority holds too.
    charge: Arc<ConnectionCharge>,
    /// The Invocation's connection budget, which each address past the
    /// first spends.
    budget: Arc<ConnectionBudget>,
    /// When the connect finished, which its exchange's wait for the head
    /// starts from.
    pub(crate) connected_at: Arc<OnceLock<Instant>>,
    /// Whether the connection holds bytes the host has not taken, which a
    /// flush of the request's body waits for.
    pub(crate) unsent: Arc<AtomicBool>,
    /// Whether the server's side failed a write, so it takes no more of the
    /// request.
    pub(crate) write_closed: Arc<AtomicBool>,
    /// The queue its exchange's waiters sleep on, woken as the connect
    /// finishes, so a wait bound by the connect's timeout takes the head's.
    pub(crate) wait: Option<Arc<WaitQueueHead>>,
    /// What one poll of the exchange's task may move on the connection.
    pub(crate) poll_budget: Arc<PollBudget>,
    /// The request's span, which a refused dial is recorded under.
    pub(crate) span: Option<SpanId>,
}

impl Connector {
    /// The connector for `host` at `port` in `net`, dialing only what each of
    /// `rulesets` admits, asking `resolver` for a named host and holding the
    /// request's `charge`, which that lookup holds too. It spends one of
    /// `budget` before its lookup or first dial leaves, as a Worker counts a
    /// `fetch` once; a spent budget answers `ConnectionLimitReached`.
    pub(crate) fn new(
        net: &Namespace,
        rulesets: Vec<Ruleset>,
        resolver: &Arc<dyn Resolver>,
        budget: &Arc<ConnectionBudget>,
        host: Host,
        port: u16,
        charge: Arc<ConnectionCharge>,
    ) -> Result<Self, HttpError> {
        budget
            .spend()
            .map_err(|_| HttpError::ConnectionLimitReached)?;
        let target = match host {
            Host::Address(ip) => Target::Address(ip),
            Host::Name(name) => Target::Named {
                lookup: NameLookup::start_holding(&**resolver, name.clone(), charge.clone()),
                name,
            },
        };
        Ok(Self {
            port,
            rulesets,
            stack: net.stack().clone(),
            target,
            ports: net.ports_of(Protocol::Http).clone(),
            tcp_sockets: net.tcp_sockets().clone(),
            charge,
            budget: budget.clone(),
            connected_at: Arc::default(),
            unsent: Arc::default(),
            write_closed: Arc::default(),
            wait: None,
            poll_budget: Arc::default(),
            span: None,
        })
    }

    /// The host and port the request named.
    pub fn authority(&self) -> (String, u16) {
        let host = match &self.target {
            Target::Address(ip) => ip.to_string(),
            Target::Named { name, .. } => name.clone(),
        };
        (host, self.port)
    }

    /// A connection to the authority, once one of its addresses answers. The
    /// connector tries each real address in turn, as an HTTP client's
    /// connector does, while a guest's TCP socket keeps a loop of its own; an
    /// address the filter refuses is passed over, and none admitted is
    /// denied, which a recorded run keeps as one refusal. Each address dialed past the first spends one of the
    /// connection budget as it is about to leave, and a spent budget ends the
    /// dial with `ConnectionLimitReached`.
    pub async fn dial(&self) -> Result<Transport, HttpError> {
        let dests = match &self.target {
            Target::Address(ip) => vec![Destination::Literal(SocketAddr::new(*ip, self.port))],
            Target::Named { lookup, .. } => poll_fn(|cx| lookup.poll_answer(cx))
                .await
                .map_err(|_| HttpError::DnsError)?
                .into_iter()
                .map(|real| Destination::Named {
                    name: lookup.name().to_string(),
                    real,
                    port: self.port,
                })
                .collect(),
        };
        let mut last = None;
        // The request spent one already, which its first dial takes.
        let prepaid = Cell::new(true);
        for dest in &dests {
            let sock = TcpSock::create_kern(&self.stack, &self.tcp_sockets);
            // Set before the dial, so the host socket takes it as it is
            // made, as an HTTP client writes each request whole; a guest's
            // own socket keeps Linux's default.
            sock.setsockopt(SockOpt::NoDelay, 1)
                .map_err(|err| HttpError::from_errno(&err))?;
            let exhausted = Cell::new(false);
            let spend = || {
                if prepaid.replace(false) {
                    Ok(())
                } else {
                    self.budget.spend().inspect_err(|_| exhausted.set(true))
                }
            };
            match sock.connect_upstream(&self.ports, &self.rulesets, dest, &self.charge, spend) {
                Err(_) if exhausted.get() => return Err(HttpError::ConnectionLimitReached),
                Err(Errno::PermissionDenied) => continue,
                Err(err) => {
                    last = Some(HttpError::from_errno(&err));
                    continue;
                }
                Ok(()) => {}
            }
            let connection = Transport {
                sock,
                poll_budget: self.poll_budget.clone(),
                unsent: self.unsent.clone(),
                write_closed: self.write_closed.clone(),
            };
            match connection.wait_for_connect().await {
                Ok(()) => return Ok(connection),
                Err(err) => last = Some(HttpError::from_errno(&err)),
            }
        }
        Err(last.unwrap_or_else(|| {
            let (host, port) = self.authority();
            let service = Some((port, Protocol::Http));
            trace_deny_access_under(self.span, DenyReason::Address, &host, service);
            HttpError::Denied
        }))
    }

    /// The connect finished, TLS over it included, so its exchange now waits
    /// for the head.
    pub(crate) fn finish_connect(&self) {
        let _ = self.connected_at.set(Instant::now());
        if let Some(wait) = &self.wait {
            wait.wake_up();
        }
    }
}

/// Where a connector dials: a literal address, or a named authority and its
/// lookup, started on the thread that sends the request, as a guest's own
/// lookup is.
enum Target {
    Address(IpAddr),
    Named {
        name: String,
        lookup: Arc<NameLookup>,
    },
}

impl fmt::Debug for Connector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Connector")
            .field("host", &self.authority().0)
            .field("port", &self.port)
            .finish()
    }
}

/// The connection the connector opened: its TCP socket, read and written
/// through tokio's I/O traits, a task waiting on the socket's wait queue as a
/// guest's poll does.
pub struct Transport {
    sock: Arc<TcpSock>,
    poll_budget: Arc<PollBudget>,
    /// Set while a write or a flush waits, so it reads as the last of them
    /// left it: hyper flushes after each write it makes.
    unsent: Arc<AtomicBool>,
    write_closed: Arc<AtomicBool>,
}

impl Transport {
    /// Wait until the connect under way settles, as Linux's
    /// `inet_wait_for_connect` waits for.
    async fn wait_for_connect(&self) -> Result<(), Errno> {
        poll_fn(|cx| self.attempt(cx, || self.sock.take_connect_outcome())).await
    }

    /// `op` once it stops answering `WouldBlock`, the task added to the
    /// socket's wait queue first, so a wake between the two is not lost. Each
    /// answer spends a step of the task's poll budget, as tokio's I/O does,
    /// so a peer that keeps the socket ready never holds one poll.
    fn attempt<T>(
        &self,
        cx: &mut Context<'_>,
        mut op: impl FnMut() -> Result<T, Errno>,
    ) -> Poll<Result<T, Errno>> {
        let coop = ready!(self.poll_budget.poll_proceed(cx));
        let outcome = match op() {
            Err(Errno::WouldBlock) => {
                self.sock.sk_sleep().add(cx.waker());
                match op() {
                    Err(Errno::WouldBlock) => return Poll::Pending,
                    outcome => outcome,
                }
            }
            outcome => outcome,
        };
        coop.made_progress();
        Poll::Ready(outcome)
    }
}

/// `err` as the I/O error tokio-rustls and hyper carry, holding the failure
/// itself so `Errno::from_io_error` reads back the very one the socket
/// answered.
fn to_io(err: Errno) -> io::Error {
    io::Error::other(CarriedErrno(err))
}

impl AsyncRead for Transport {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let read = this.attempt(cx, || this.sock.recvmsg(buf.initialize_unfilled()));
        read.map(|read| read.map(|(n, _)| buf.advance(n)).map_err(to_io))
    }
}

impl AsyncWrite for Transport {
    /// Queue what fits of `buf`. A peer that closed takes it as if sent and
    /// leaves the failure to the read past what arrived, since hyper ends the
    /// connection on a failed write with the response unread, where CRuby's
    /// `Net::HTTP` reads it past an `EPIPE`.
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let written = this.attempt(cx, || match this.sock.sendmsg(buf) {
            Err(err @ (Errno::ConnectionReset | Errno::ConnectionAborted | Errno::BrokenPipe)) => {
                this.sock.report_error(err);
                this.write_closed.store(true, Ordering::Release);
                Ok(buf.len())
            }
            written => written,
        });
        this.unsent.store(written.is_pending(), Ordering::Release);
        written.map_err(to_io)
    }

    /// Wait until the host took every byte queued, which the socket's end
    /// lets go of too.
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let flushed = this.attempt(cx, || {
            if this.sock.is_drained() {
                Ok(())
            } else {
                Err(Errno::WouldBlock)
            }
        });
        this.unsent.store(flushed.is_pending(), Ordering::Release);
        flushed.map_err(to_io)
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(self.sock.shutdown(Shutdown::Write).map_err(to_io))
    }
}

/// The connection's end releases its socket, which sends what it still
/// holds before its FIN, as a closed socket does.
impl Drop for Transport {
    fn drop(&mut self) {
        self.sock.release();
        // No write or flush waits any more, though the last one did.
        self.unsent.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A failure the upstream socket answers reaches the HTTP seam through
    // tokio-rustls and hyper, which carry only io::Error.
    #[test]
    fn a_sockets_failure_reads_back_as_itself_through_an_io_error() {
        let failures = [
            Errno::ConnectionReset,
            Errno::TimedOut,
            Errno::OutOfMemory,
            Errno::HostUnreachable,
        ];
        assert_eq!(
            (
                failures
                    .clone()
                    .map(|err| Errno::from_io_error(&to_io(err))),
                HttpError::from_tls(&to_io(Errno::OutOfMemory))
            ),
            (failures, HttpError::Internal),
            "a failure the upstream socket answers must read back as the same errno once it \
             crosses an io::Error, so a failure for want of memory answers internal-error"
        );
    }
}
