//! The network stack beneath a namespace's socket layer, the one part of it a
//! Host App may replace, as gVisor's `inet.Stack` is: runsc picks the host's
//! own, `hostinet`, or another for each sandbox, while the socket layer above
//! stays the kernel's. Each socket a stack hands out is non-blocking, so the
//! reactor waits on it and no call blocks a thread.

use std::io;
use std::net::{IpAddr, SocketAddr, TcpStream, UdpSocket};

use super::lookup::{Resolver, Resolving};

/// The host network a namespace's sockets reach, as gVisor's `inet.Stack`.
/// The socket layer dials through it only once its rules admit the address.
pub trait Stack: Send + Sync {
    /// A non-blocking stream to `addr`, whose connect may still be under way,
    /// as a non-blocking `connect` answers `EINPROGRESS`.
    fn connect(&self, addr: SocketAddr) -> io::Result<TcpStream>;

    /// The host's own addresses, as gVisor's `Stack.InterfaceAddrs` lists
    /// them, read at each connect. A stack with none answers an empty list;
    /// one that cannot read them, or does not say, answers a failure, and the
    /// connect is refused rather than judged as if the host had none.
    fn interface_addrs(&self) -> io::Result<Vec<IpAddr>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    /// A non-blocking datagram socket bound to an ephemeral port and connected
    /// to `addr`, as `ip4_datagram_connect` connects one, so it sends to and
    /// hears from that one peer. A stack with no datagrams answers
    /// `Unsupported`.
    fn datagram_connect(&self, _addr: SocketAddr) -> io::Result<UdpSocket> {
        Err(io::ErrorKind::Unsupported.into())
    }

    /// Where a datagram socket this stack handed out, bound at `local`,
    /// sends once the guest points it at `addr`, keeping its port, as
    /// `ip_route_connect` routes a socket connected again; `None` when the
    /// socket cannot, as one in another family than where it sends, and a
    /// fresh one is made through `datagram_connect`. The host's own stack
    /// sends to `addr` itself; one that sends elsewhere from
    /// `datagram_connect` answers alike here.
    fn route_connect(&self, local: SocketAddr, addr: SocketAddr) -> io::Result<Option<SocketAddr>> {
        Ok(is_same_family(local, addr).then_some(addr))
    }
}

/// Whether `local` and `peer` are both IPv4 or both IPv6, as a socket bound
/// at one may connect to the other.
pub(crate) fn is_same_family(local: SocketAddr, peer: SocketAddr) -> bool {
    local.is_ipv4() == peer.is_ipv4()
}

/// The host's own network: its TCP and UDP sockets, as gVisor's `hostinet`
/// hands a sandbox the host's sockets, and the host's resolver.
#[derive(Default)]
pub struct HostInet;

impl Stack for HostInet {
    fn connect(&self, addr: SocketAddr) -> io::Result<TcpStream> {
        Ok(mio::net::TcpStream::connect(addr)?.into())
    }

    /// The host's own UDP, bound to an ephemeral port of `addr`'s family.
    fn datagram_connect(&self, addr: SocketAddr) -> io::Result<UdpSocket> {
        let socket = UdpSocket::bind(super::resolv::any_address_of(addr))?;
        socket.connect(addr)?;
        socket.set_nonblocking(true)?;
        Ok(socket)
    }

    fn interface_addrs(&self) -> io::Result<Vec<IpAddr>> {
        super::resolv::interface_addrs()
    }
}

impl Resolver for HostInet {
    /// The host's resolver, asked for `name` with its trailing dot, so no
    /// search domain lengthens it.
    fn resolve(&self, name: &str) -> Resolving {
        super::resolv::resolve(&format!("{name}."))
    }
}

/// Stacks the net tests share.
#[cfg(test)]
pub(crate) mod testing {
    use std::future::Future;
    use std::io;
    use std::net::{IpAddr, SocketAddr, TcpStream, UdpSocket};
    use std::pin::Pin;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::task::{Context, Poll};

    use super::{Resolver, Stack};
    use crate::net::lookup::LookupError;

    /// A stack refusing every dial, TCP or UDP, counting how often it is
    /// asked, beside a resolver that resolves nothing.
    #[derive(Default)]
    pub(crate) struct CountsDials(AtomicUsize);

    impl CountsDials {
        /// How many dials it refused.
        pub(crate) fn dials(&self) -> usize {
            self.0.load(Ordering::SeqCst)
        }
    }

    impl Stack for CountsDials {
        fn connect(&self, _addr: SocketAddr) -> io::Result<TcpStream> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(io::ErrorKind::ConnectionRefused.into())
        }

        fn datagram_connect(&self, _addr: SocketAddr) -> io::Result<UdpSocket> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(io::ErrorKind::ConnectionRefused.into())
        }
    }

    impl Resolver for CountsDials {
        fn resolve(&self, _name: &str) -> crate::net::Resolving {
            Box::pin(std::future::ready(Err(LookupError::Fail)))
        }
    }

    /// A host refusing every dial, whose resolver says each query started,
    /// then never answers, counting the queries dropped.
    pub(crate) struct StallsLookups {
        starts: Mutex<mpsc::Sender<()>>,
        cancelled: Arc<AtomicUsize>,
    }

    impl StallsLookups {
        pub(crate) fn new(starts: mpsc::Sender<()>) -> Self {
            Self {
                starts: Mutex::new(starts),
                cancelled: Arc::default(),
            }
        }

        /// How many queries were dropped unanswered.
        pub(crate) fn cancelled(&self) -> usize {
            self.cancelled.load(Ordering::SeqCst)
        }
    }

    impl Stack for StallsLookups {
        fn connect(&self, _addr: SocketAddr) -> io::Result<TcpStream> {
            Err(io::ErrorKind::ConnectionRefused.into())
        }
    }

    impl Resolver for StallsLookups {
        fn resolve(&self, _name: &str) -> crate::net::Resolving {
            let _ = self.starts.lock().unwrap().send(());
            Box::pin(NeverAnswers(self.cancelled.clone()))
        }
    }

    /// One query that never answers, counted as it drops.
    struct NeverAnswers(Arc<AtomicUsize>);

    impl Future for NeverAnswers {
        type Output = Result<Vec<IpAddr>, LookupError>;

        fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
            Poll::Pending
        }
    }

    impl Drop for NeverAnswers {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
}
