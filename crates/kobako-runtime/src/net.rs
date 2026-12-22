//! The guest's sockets, as Linux's `net/` makes them: a socket is a file, the
//! network stack beneath dials the host, and the guest waits on the socket's
//! wait queue. What may be reached is the egress Grant's to say.

mod connections;
pub(crate) mod credential;
mod http;
mod l7_proxy;
mod lookup;
mod mock;
mod nameserver;
mod namespace;
mod resolv;
mod skbuff;
mod socket;
mod stack;
mod task;
mod tcp;
#[cfg(test)]
pub(crate) mod testing;
mod tls;
mod transport;
mod udp;

pub use crate::egress::Scheme;
pub use connections::{ConnectionBudget, OpenConnections, process_connections};
#[cfg(test)]
pub(crate) use http::HyperOutbound;
pub use http::{
    Exchange, FieldError, Fields, HttpError, MAX_FIELD_SIZE, OutgoingRequest, RequestBody,
    ResponseHead, Timeouts, is_authority, is_scheme, is_token, to_field_name, to_field_value,
    to_origin_form,
};
pub use l7_proxy::L7Proxy;
pub use lookup::{LookupError, NameLookup, Resolver, Resolving};
pub use mock::{Hold, IpProtocol, Mock, TrustedCaError};
pub use nameserver::Nameserver;
pub use namespace::Namespace;
pub use socket::{
    AddressFamily, MAX_SOCKET_BUFFER, ProtoOps, SockOpt, sock_alloc_file, sys_bind, sys_connect,
};
pub use stack::{HostInet, Stack};
pub use tcp::{MAX_TCP_KEEPCNT, MAX_TCP_KEEPIDLE, MAX_TCP_KEEPINTVL, TcpSock};
pub use tls::first_trusted_host;
pub(crate) use tls::load_platform_verifier;
pub use udp::{MAX_DATAGRAM, UdpSock};

use std::sync::Arc;

use crate::egress::{Egress, EntryError};

/// The namespace every entry of `egresses` makes, with the nameserver and the
/// L7 proxy that run in it, as Linux's `setup_net` brings up each pernet
/// subsystem of a new namespace; refused for an endpoint a ruleset cannot
/// compile. Its sockets dial through `stack`, and both proxies ask `resolver`
/// upstream. Each entry is read once, so its header rewrites and credentials bind to the very
/// endpoints that judge reach, and its `resolve` and request policies come
/// from one answer.
pub fn setup_net<'a>(
    egresses: impl IntoIterator<Item = &'a Egress>,
    stack: Arc<dyn Stack>,
    resolver: Arc<dyn Resolver>,
) -> Result<(Arc<Namespace>, Arc<Nameserver>, L7Proxy), EntryError> {
    let mut endpoints = Vec::new();
    let mut resolve = Vec::new();
    let mut request = Vec::new();
    let mut bindings = Vec::new();
    for egress in egresses {
        let own = egress.endpoints();
        let policies = egress.policies();
        endpoints.extend(own.iter().cloned());
        resolve.extend(policies.resolve);
        request.extend(policies.request);
        bindings.push(l7_proxy::Binding {
            endpoints: own,
            headers: egress.headers(),
            credentials: egress.credentials(),
        });
    }
    let net = Arc::new(Namespace::new(endpoints, stack)?);
    let nameserver = Nameserver::new(net.clone(), resolver.clone(), resolve.clone());
    let l7_proxy = L7Proxy::new(net.clone(), resolver, resolve, request, bindings)?;
    Ok((net, Arc::new(nameserver), l7_proxy))
}
