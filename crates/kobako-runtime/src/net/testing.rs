//! A test's Invocation, holding its network as a Wasm Driver holds one: the
//! namespace, the nameserver and the L7 proxy running in it, and the
//! connections it charges; and the stacks and steps the tests of each share.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::ops::Deref;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::http::{Exchange, HttpError, HyperOutbound, Outbound, OutgoingRequest};
use super::lookup::{LookupError, NameLookup, Resolver, Resolving};
use super::socket::{sys_connect, AddressFamily};
use super::{
    setup_net, ConnectionBudget, HostInet, L7Proxy, Nameserver, Namespace, OpenConnections,
    ProtoOps, Stack, TcpSock,
};
use crate::cred::Cred;
use crate::egress::{Builder, Egress, Endpoint, EntryError, Name, Protocol};
use crate::Errno;

/// What a Wasm Driver holds of an Invocation for its network: the parts
/// `setup_net` makes, as a task reaches its network namespace, and the
/// connections they charge, as its cgroup counts them apart. It stands for
/// its namespace wherever a socket takes one.
pub(crate) struct Invocation {
    pub(crate) namespace: Arc<Namespace>,
    pub(crate) nameserver: Arc<Nameserver>,
    pub(crate) l7_proxy: L7Proxy,
    pub(crate) open_connections: Arc<OpenConnections>,
    pub(crate) connection_budget: Arc<ConnectionBudget>,
}

impl Invocation {
    /// The network every entry of `egresses` makes, dialing through `stack`
    /// and asking `resolver`, holding at most `open_connection_limit` open
    /// and making at most `connection_limit` in all.
    pub(crate) fn new(
        egresses: &[&Egress],
        stack: Arc<dyn Stack>,
        resolver: Arc<dyn Resolver>,
        open_connection_limit: Option<usize>,
        connection_limit: Option<usize>,
    ) -> Result<Self, EntryError> {
        let (namespace, nameserver, l7_proxy) =
            setup_net(egresses.iter().copied(), stack, resolver)?;
        Ok(Self {
            namespace,
            nameserver,
            l7_proxy,
            open_connections: OpenConnections::new(open_connection_limit),
            connection_budget: ConnectionBudget::new(connection_limit),
        })
    }

    /// The network `egress` alone makes, dialing through `stack`, which
    /// also looks names up, and sending through `outbound`, with no
    /// connection limit; its endpoints must compile.
    pub(crate) fn for_egress<F: Stack + Resolver + 'static>(
        egress: &Egress,
        stack: Arc<F>,
        outbound: Arc<dyn Outbound>,
    ) -> Self {
        Self::new(&[egress], stack.clone(), stack, None, None)
            .expect("the endpoints compile")
            .with_outbound(outbound)
    }

    /// This network's L7 proxy sending through `outbound` in place of
    /// kobako's own seam, so a test sees what the proxy hands it.
    pub(crate) fn with_outbound(self, outbound: Arc<dyn Outbound>) -> Self {
        Self {
            l7_proxy: self.l7_proxy.with_outbound(outbound),
            ..self
        }
    }

    /// Connect `sock` to `addr` as `cred`, charging this network's
    /// connections.
    pub(crate) fn connect(
        &self,
        cred: &Cred,
        sock: &dyn ProtoOps,
        addr: Option<SocketAddr>,
    ) -> Result<(), Errno> {
        sys_connect(
            &self.namespace,
            cred,
            sock,
            addr,
            &self.open_connections,
            &self.connection_budget,
        )
    }

    /// Ask the nameserver for `name`, charging this network's connections.
    pub(crate) fn resolve(&self, name: &str) -> Result<Arc<NameLookup>, LookupError> {
        self.nameserver
            .resolve(name, &self.open_connections, &self.connection_budget)
    }

    /// Send `request` through the L7 proxy as `cred`, charging this
    /// network's connections.
    pub(crate) fn send(
        &self,
        cred: &Arc<Cred>,
        request: OutgoingRequest,
    ) -> Result<Arc<Exchange>, HttpError> {
        self.l7_proxy.send(
            cred,
            request,
            &self.open_connections,
            &self.connection_budget,
        )
    }
}

impl Deref for Invocation {
    type Target = Namespace;

    fn deref(&self) -> &Namespace {
        &self.namespace
    }
}

/// A stack resolving every name to what `answers` holds, counting each
/// lookup, recording each address dialed, and holding `local` as the host's
/// own addresses, unless `local_unreadable` says it cannot read them.
#[derive(Default)]
pub(crate) struct ResolvesNames {
    pub(crate) answers: Mutex<Vec<IpAddr>>,
    pub(crate) lookups: AtomicUsize,
    pub(crate) dials: Mutex<Vec<SocketAddr>>,
    pub(crate) local: Vec<IpAddr>,
    pub(crate) local_unreadable: bool,
}

impl Stack for ResolvesNames {
    fn connect(&self, addr: SocketAddr) -> io::Result<std::net::TcpStream> {
        self.dials.lock().unwrap().push(addr);
        Err(io::ErrorKind::ConnectionRefused.into())
    }

    fn interface_addrs(&self) -> io::Result<Vec<IpAddr>> {
        match self.local_unreadable {
            true => Err(io::ErrorKind::PermissionDenied.into()),
            false => Ok(self.local.clone()),
        }
    }
}

impl Resolver for ResolvesNames {
    fn resolve(&self, _name: &str) -> Resolving {
        self.lookups.fetch_add(1, Ordering::SeqCst);
        Box::pin(std::future::ready(Ok(self.answers.lock().unwrap().clone())))
    }
}

/// A network of `endpoints` over `stack`, its one entry refusing to resolve
/// `refused`.
pub(crate) fn resolving_network(
    endpoints: Vec<Endpoint>,
    refused: &'static str,
    stack: Arc<ResolvesNames>,
) -> Invocation {
    let mut entry = Builder::default();
    endpoints.into_iter().for_each(|endpoint| {
        entry.endpoint(endpoint);
    });
    entry.resolve_policy(move |name: &Name<'_>| name.name != refused);
    let egress = Egress::new("names", Arc::new(entry)).unwrap();
    Invocation::for_egress(&egress, stack, Arc::new(HyperOutbound::through(&HostInet)))
}

/// A `tcp` endpoint naming `host` at `port`.
pub(crate) fn tcp(host: &str, port: u16) -> Endpoint {
    Endpoint::new(host, port)
        .unwrap()
        .with_protocol(Protocol::Tcp)
}

/// The answer `lookup` settles on.
pub(crate) fn wait_for_answer(lookup: &NameLookup) -> Result<Vec<IpAddr>, LookupError> {
    let mut answer = None;
    crate::sched::testing::wait_until(
        "a lookup answering, so its resolver never answered or never woke it",
        || {
            answer = lookup.answer();
            answer.is_some()
        },
    );
    answer.expect("the lookup answered")
}

/// The virtual addresses a lookup of `name` hands out, at port 6379.
pub(crate) fn resolve_virtual_addresses(net: &Invocation, name: &str) -> Vec<SocketAddr> {
    let lookup = net.resolve(name).expect("the lookup starts");
    wait_for_answer(&lookup).expect("the name resolves");
    net.nameserver
        .alloc_virtual_addresses(&lookup)
        .expect("the lookup settled")
        .expect("the range has room")
        .into_iter()
        .map(|ip| SocketAddr::new(ip, 6379))
        .collect()
}

/// The one virtual address a lookup of `name`, answering one address, hands
/// out.
pub(crate) fn resolve_virtual_address(net: &Invocation, name: &str) -> SocketAddr {
    let [at] = resolve_virtual_addresses(net, name)[..] else {
        panic!("a lookup answering one address hands out one virtual address");
    };
    at
}

/// A new TCP socket `net` connects to `addr` as `cred`.
pub(crate) fn dial(
    net: &Invocation,
    cred: &Arc<Cred>,
    addr: SocketAddr,
) -> Result<Arc<TcpSock>, Errno> {
    let sock = TcpSock::create(net, AddressFamily::Inet)?;
    net.connect(cred, sock.as_ref(), Some(addr)).map(|()| sock)
}

/// Wait until `sock`'s connect settles.
pub(crate) fn settle(sock: &TcpSock) {
    crate::sched::testing::wait_until(
        "a connect settling, so the reactor never woke its socket",
        || !matches!(sock.take_connect_outcome(), Err(Errno::WouldBlock)),
    );
}
