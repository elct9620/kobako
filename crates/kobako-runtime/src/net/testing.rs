//! The network a test's Invocation reaches, made as a Wasm Driver makes one:
//! the namespace, the nameserver and the L7 proxy running in it, and the
//! connections it charges.

use std::net::SocketAddr;
use std::ops::Deref;
use std::sync::Arc;

use super::http::{Exchange, HttpError, Outbound, OutgoingRequest};
use super::lookup::{LookupError, NameLookup, Resolver};
use super::socket::sys_connect;
use super::{ConnectionBudget, L7Proxy, Nameserver, Namespace, OpenConnections, ProtoOps, Stack};
use crate::cred::Cred;
use crate::network::{EntryError, Network};
use crate::Errno;

pub(crate) struct Net {
    pub(crate) namespace: Arc<Namespace>,
    pub(crate) nameserver: Arc<Nameserver>,
    pub(crate) l7_proxy: L7Proxy,
    pub(crate) open_connections: Arc<OpenConnections>,
    pub(crate) budget: Arc<ConnectionBudget>,
}

impl Net {
    /// The network every entry of `networks` makes, dialing through `stack`
    /// and asking `resolver`, holding at most `open_connection_limit` open
    /// and making at most `connection_limit` in all.
    pub(crate) fn new(
        networks: &[&Network],
        stack: Arc<dyn Stack>,
        resolver: Arc<dyn Resolver>,
        open_connection_limit: Option<usize>,
        connection_limit: Option<usize>,
    ) -> Result<Self, EntryError> {
        let endpoints = networks
            .iter()
            .map(|network| network.endpoints())
            .collect::<Vec<_>>();
        let namespace = Arc::new(Namespace::new(endpoints.iter().flatten().cloned(), stack)?);
        let nameserver = Arc::new(Nameserver::new(
            networks.iter().copied(),
            namespace.clone(),
            resolver,
        ));
        let entries = networks
            .iter()
            .copied()
            .zip(endpoints.iter().map(Vec::as_slice));
        Ok(Self {
            l7_proxy: L7Proxy::new(entries, nameserver.clone())?,
            namespace,
            nameserver,
            open_connections: OpenConnections::new(open_connection_limit),
            budget: ConnectionBudget::new(connection_limit),
        })
    }

    /// The network `network` alone makes, dialing through `stack`, which
    /// also looks names up, and sending through `outbound`, with no
    /// connection limit; its endpoints must compile.
    pub(crate) fn for_network<F: Stack + Resolver + 'static>(
        network: &Network,
        stack: Arc<F>,
        outbound: Arc<dyn Outbound>,
    ) -> Self {
        Self::new(&[network], stack.clone(), stack, None, None)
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
            &self.budget,
        )
    }

    pub(crate) fn resolve(&self, name: &str) -> Result<Arc<NameLookup>, LookupError> {
        self.nameserver
            .resolve(name, &self.open_connections, &self.budget)
    }

    pub(crate) fn send(
        &self,
        cred: &Arc<Cred>,
        request: OutgoingRequest,
    ) -> Result<Arc<Exchange>, HttpError> {
        self.l7_proxy
            .send(cred, request, &self.open_connections, &self.budget)
    }
}

impl Deref for Net {
    type Target = Namespace;

    fn deref(&self) -> &Namespace {
        &self.namespace
    }
}
