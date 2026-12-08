//! The guest's sockets, as Linux's `net/` makes them: a socket is a file, the
//! network stack beneath dials the host, and the guest waits on the socket's
//! wait queue. What may be reached is the Network Grant's to say.

mod backends;
mod connections;
mod credential;
mod http;
mod l7_proxy;
mod lookup;
mod mock;
mod nameserver;
mod namespace;
mod reactor;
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

pub use backends::Backends;
pub use connections::{process_connections, ConnectionBudget, OpenConnections};
#[cfg(test)]
pub(crate) use http::HyperOutbound;
pub use http::{
    is_authority, is_scheme, is_token, to_field_name, to_field_value, to_origin_form, Exchange,
    FieldError, Fields, HttpError, OutgoingRequest, RequestBody, ResponseHead, Scheme, Timeouts,
    MAX_FIELD_SIZE,
};
pub use l7_proxy::L7Proxy;
pub use lookup::{LookupError, NameLookup, Resolver, Resolving};
pub use mock::{Hold, IpProtocol, Mock};
pub use nameserver::Nameserver;
pub use namespace::Namespace;
pub use socket::{
    sock_alloc_file, sys_bind, sys_connect, AddressFamily, ProtoOps, SockOpt, MAX_SOCKET_BUFFER,
};
pub use stack::{HostInet, Stack};
pub use tcp::{TcpSock, MAX_TCP_KEEPCNT, MAX_TCP_KEEPIDLE, MAX_TCP_KEEPINTVL};
pub use tls::first_trusted_host;
pub(crate) use tls::load_platform_verifier;
pub(crate) use tls::platform_tls;
pub use udp::{UdpSock, MAX_DATAGRAM};
