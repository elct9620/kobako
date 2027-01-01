//! The network namespace one Invocation's entries make, as Linux's `struct
//! net` holds the rules every socket of a namespace passes, the ports its
//! sockets hold, and the stack that dials it. It also holds the virtual
//! addresses the nameserver hands out, one for each real address a name
//! resolved to, which the socket layer's `connect4` reads. The nameserver
//! and the L7 proxy run in it and the connections are counted apart from it,
//! so it knows of none of them.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use super::socket::{BindHash, VIRTUAL_BASE, VIRTUAL_SIZE};
use super::{Stack, TcpSock};
use crate::egress::{Endpoint, EntryError, Protocol, Ruleset};

/// What the guest may reach, the stack that dials it, the ports its sockets
/// hold, and the virtual addresses handed out.
pub struct Namespace {
    ruleset: Arc<Ruleset>,
    stack: Arc<dyn Stack>,
    translations: Mutex<Translations>,
    /// The virtual ports TCP sockets hold, and those UDP sockets hold, as
    /// TCP keeps its `bhash` and UDP its `udp_table`.
    tcp_ports: Arc<BindHash>,
    udp_ports: Arc<BindHash>,
    /// Every TCP socket made here, for the Invocation's end to close.
    tcp_sockets: Arc<TcpSockets>,
}

/// Each real address a name looked up resolved to, with the name, at its
/// virtual address's offset from the bottom of the range.
#[derive(Default)]
pub(crate) struct Translations {
    pub(crate) entries: Vec<(String, IpAddr)>,
}

impl Translations {
    /// The offsets of `name`'s entries and the real addresses they hold, in
    /// the order its lookup answered them.
    pub(crate) fn entries_by_name<'a>(
        &'a self,
        name: &'a str,
    ) -> impl Iterator<Item = (u32, IpAddr)> + 'a {
        (0u32..)
            .zip(&self.entries)
            .filter(move |(_, (entry, _))| entry == name)
            .map(|(offset, (_, real))| (offset, *real))
    }
}

/// Every TCP socket an Invocation made, the guest's and the L7 proxy's
/// upstream ones alike, so each one still open closes with the Invocation.
#[derive(Default)]
pub(crate) struct TcpSockets(Mutex<Vec<Weak<TcpSock>>>);

impl TcpSockets {
    /// Hold `sock`, so it closes with the Invocation should it still be open,
    /// as a namespace's exit ends its sockets.
    pub(crate) fn hold(&self, sock: &Arc<TcpSock>) {
        let mut sockets = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        sockets.retain(|sock| sock.strong_count() > 0);
        sockets.push(Arc::downgrade(sock));
    }

    /// Every socket still held, so a test reaches one a proxy dialed.
    #[cfg(test)]
    pub(crate) fn to_vec(&self) -> Vec<Arc<TcpSock>> {
        let sockets = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        sockets.iter().filter_map(Weak::upgrade).collect()
    }
}

/// The Invocation's end closes every socket still open, so nothing waits on
/// one for good, and leaves the process to send what they queued.
impl Drop for Namespace {
    fn drop(&mut self) {
        let sockets = std::mem::take(
            &mut *self
                .tcp_sockets
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        for sock in sockets.iter().filter_map(Weak::upgrade) {
            sock.exit();
        }
    }
}

impl Namespace {
    /// The namespace the entries' `endpoints` make together, dialing through
    /// `stack`, refused for an endpoint the ruleset cannot compile.
    pub fn new(
        endpoints: impl IntoIterator<Item = Endpoint>,
        stack: Arc<dyn Stack>,
    ) -> Result<Self, EntryError> {
        let ruleset = Ruleset::new(endpoints)?;
        Ok(Self {
            ruleset: Arc::new(ruleset),
            stack,
            translations: Mutex::default(),
            tcp_ports: BindHash::new(),
            udp_ports: BindHash::new(),
            tcp_sockets: Arc::default(),
        })
    }

    /// The real addresses `name` was translated to, in the order its lookup
    /// answered; none for a name never looked up here.
    pub(crate) fn real_addresses_of(&self, name: &str) -> Vec<IpAddr> {
        self.translations()
            .entries_by_name(name)
            .map(|(_, real)| real)
            .collect()
    }

    /// The table of virtual addresses, which the nameserver writes and
    /// `connect4` reads.
    pub(crate) fn translations(&self) -> MutexGuard<'_, Translations> {
        self.translations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The virtual ports `protocol`'s sockets hold here.
    pub(crate) fn ports_of(&self, protocol: Protocol) -> &Arc<BindHash> {
        match protocol {
            Protocol::Udp => &self.udp_ports,
            Protocol::Tcp | Protocol::Http => &self.tcp_ports,
        }
    }

    /// The name a virtual address stands for and the real address it stands
    /// for.
    fn translate(&self, ip: Ipv4Addr) -> Option<(String, IpAddr)> {
        let offset = u32::from(ip).checked_sub(VIRTUAL_BASE)?;
        self.translations()
            .entries
            .get(usize::try_from(offset).ok()?)
            .cloned()
    }

    /// The network stack this namespace's sockets reach the host through.
    pub(crate) fn stack(&self) -> &Arc<dyn Stack> {
        &self.stack
    }

    /// The rules every connection made here passes.
    pub(crate) fn ruleset(&self) -> &Arc<Ruleset> {
        &self.ruleset
    }

    /// The TCP sockets made here, which end with the Invocation.
    pub(crate) fn tcp_sockets(&self) -> &Arc<TcpSockets> {
        &self.tcp_sockets
    }

    /// What `addr` stands for when it lies in the virtual range: its name and
    /// real address, or `None` inside the range when no name holds it.
    pub(crate) fn translation_of(&self, addr: SocketAddr) -> Option<Option<(String, IpAddr)>> {
        match addr.ip() {
            IpAddr::V4(ip) if u32::from(ip) & !(VIRTUAL_SIZE - 1) == VIRTUAL_BASE => {
                Some(self.translate(ip))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use super::super::http::{HttpError, OutgoingRequest};
    use super::super::lookup::Resolver;
    use super::super::socket::{AddressFamily, sys_bind};
    use super::super::stack::testing::CountsDials;
    use super::super::testing::{
        Invocation, ResolvesNames, dial, resolve_virtual_address, resolve_virtual_addresses,
        resolving_network, settle, tcp,
    };
    use super::super::{HostInet, UdpSock};
    use super::*;
    use crate::Errno;
    use crate::cred::Cred;
    use crate::egress::Scheme;
    use crate::egress::{Addresses, Endpoint, Entry, Policies};
    use crate::egress::{Connection, Egress};
    use crate::grant::Grant;
    use crate::security::{SecurityOperations, prepare_creds, restrict_self};

    /// Each connection a policy was asked about.
    type AskedConnections = Arc<Mutex<Vec<(String, u16, Protocol)>>>;

    /// An entry reaching `127.0.0.1:4567` over TCP and `127.0.0.1:4568` over
    /// UDP, its connect policy recording what it saw and answering `allows`.
    struct RecordsConnects {
        allows: bool,
        connections: AskedConnections,
    }

    impl Entry for RecordsConnects {
        fn endpoints(&self) -> Vec<Endpoint> {
            vec![
                Endpoint::new("127.0.0.1", 4567)
                    .unwrap()
                    .with_protocol(Protocol::Tcp),
                Endpoint::new("127.0.0.1", 4568)
                    .unwrap()
                    .with_protocol(Protocol::Udp),
            ]
        }

        fn policies(&self) -> Policies {
            let (allows, connections) = (self.allows, self.connections.clone());
            Policies::default().with_connect_policy(Arc::new(move |connection: &Connection<'_>| {
                connections.lock().unwrap().push((
                    connection.host.to_string(),
                    connection.port,
                    connection.protocol,
                ));
                allows
            }))
        }
    }

    /// A network of one entry per `allows`, and the Cred its entries'
    /// connect policies restrict.
    fn network(allows: &[bool]) -> (Invocation, Arc<Cred>, Arc<CountsDials>, AskedConnections) {
        limited_network(allows, None, None, &[])
    }

    /// A network of one entry per `allows`, whose Invocation holds at most
    /// `open` connections at once and makes at most
    /// `total`, and the Cred the Driver makes for it: `modules`, then the
    /// entries' connect policies.
    fn limited_network(
        allows: &[bool],
        open: Option<usize>,
        total: Option<usize>,
        modules: &[Arc<dyn SecurityOperations>],
    ) -> (Invocation, Arc<Cred>, Arc<CountsDials>, AskedConnections) {
        let connections = Arc::new(Mutex::new(Vec::new()));
        let egresses = allows
            .iter()
            .enumerate()
            .map(|(index, allows)| {
                let entry = RecordsConnects {
                    allows: *allows,
                    connections: connections.clone(),
                };
                Egress::new(format!("entry{index}"), Arc::new(entry)).unwrap()
            })
            .collect::<Vec<_>>();
        let stack = Arc::new(CountsDials::default());
        let net = Invocation::new(
            &egresses.iter().collect::<Vec<_>>(),
            stack.clone(),
            stack.clone(),
            open,
            total,
        )
        .expect("the endpoints compile");
        let grants = egresses.into_iter().map(Grant::Egress).collect::<Vec<_>>();
        let cred =
            restrict_self(&prepare_creds(modules, None), &grants).expect("every Mount stands");
        (net, cred, stack, connections)
    }

    // @behavior NW-022
    #[test]
    fn a_connect_past_the_sandboxs_cap_answers_eagain() {
        let (net, cred, stack, _) = limited_network(&[true], Some(0), None, &[]);
        let answer = dial(&net, &cred, "127.0.0.1:4567".parse().unwrap());
        assert!(
            matches!(answer, Err(Errno::WouldBlock)) && stack.dials() == 0,
            "a socket's connect past the Sandbox's cap must answer EAGAIN, dialing nothing"
        );
    }

    // @behavior NW-059
    #[test]
    fn an_invocation_past_its_connection_limit_answers_eagain() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut entry = crate::egress::Builder::default();
        entry.endpoint(
            Endpoint::new("127.0.0.1", listener.local_addr().unwrap().port())
                .unwrap()
                .with_protocol(Protocol::Tcp),
        );
        let egress = Egress::new("db", Arc::new(entry)).unwrap();
        let net = host_network(&egress, Some(2));
        let cred = prepare_creds(&[], None);
        let addr = listener.local_addr().unwrap();
        drop([dial(&net, &cred, addr), dial(&net, &cred, addr)]);
        let third = dial(&net, &cred, addr);
        assert!(
            matches!(third, Err(Errno::WouldBlock)),
            "a socket's connect past the Invocation's connection limit must answer EAGAIN even \
             once the earlier connections closed"
        );
    }

    /// Whether a task waiting here was woken.
    #[derive(Default)]
    struct RecordsWake(std::sync::atomic::AtomicBool);

    impl std::task::Wake for RecordsWake {
        fn wake(self: Arc<Self>) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    // @behavior NW-233
    #[test]
    fn the_invocations_end_aborts_a_socket_something_waits_on() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut entry = crate::egress::Builder::default();
        entry
            .endpoint(
                Endpoint::new("127.0.0.1", listener.local_addr().unwrap().port())
                    .unwrap()
                    .with_protocol(Protocol::Tcp),
            )
            .endpoint(Endpoint::new("127.0.0.1", listener.local_addr().unwrap().port()).unwrap());
        let egress = Egress::new("db", Arc::new(entry)).unwrap();
        let net = host_network(&egress, None);
        let cred = prepare_creds(&[], None);
        let sock = dial(&net, &cred, listener.local_addr().unwrap()).unwrap();
        let (_peer, _) = listener.accept().unwrap();
        settle(&sock);
        let wake = Arc::new(RecordsWake::default());
        sock.sk_sleep().add(&std::task::Waker::from(wake.clone()));
        let mut file = crate::net::sock_alloc_file(sock, &cred);
        let request = net
            .send(
                &cred,
                OutgoingRequest::new(
                    "GET",
                    Scheme::Http,
                    listener.local_addr().unwrap().to_string(),
                ),
            )
            .expect("an endpoint names the authority");
        let (_upstream, _) = listener.accept().unwrap();
        drop(net);
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let answer = loop {
            match request.response() {
                Some(answer) => break answer.err(),
                None if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(1))
                }
                None => break None,
            }
        };
        assert_eq!(
            (
                wake.0.load(Ordering::SeqCst),
                file.read(&mut [0; 8]).err(),
                answer
            ),
            (
                true,
                Some(Errno::ConnectionAborted),
                Some(HttpError::ConnectionTerminated)
            ),
            "the Invocation's end must wake a task waiting on a connected TCP socket, whose read \
             then answers ECONNABORTED, and fail an HTTP request awaiting its response head with \
             connection-terminated"
        );
    }

    // @behavior NW-164
    #[test]
    fn the_invocations_end_sends_what_its_sockets_queued() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut entry = crate::egress::Builder::default();
        entry.endpoint(
            Endpoint::new("127.0.0.1", listener.local_addr().unwrap().port())
                .unwrap()
                .with_protocol(Protocol::Tcp),
        );
        let egress = Egress::new("db", Arc::new(entry)).unwrap();
        let net = host_network(&egress, None);
        let cred = prepare_creds(&[], None);
        let full = || {
            let sock = dial(&net, &cred, listener.local_addr().unwrap()).unwrap();
            let (peer, _) = listener.accept().unwrap();
            peer.set_read_timeout(Some(crate::sched::testing::MAX_WAIT))
                .unwrap();
            settle(&sock);
            let mut file = crate::net::sock_alloc_file(sock, &cred);
            let mut total = 0;
            while let Ok(n) = file.write(&[7; 16 * 1024]) {
                total += n;
            }
            (file, peer, total)
        };
        let (released_file, released_peer, released_total) = full();
        let (open_file, open_peer, open_total) = full();
        drop(released_file);
        drop(net);
        let read = [released_peer, open_peer].map(|mut peer| {
            let mut buf = Vec::new();
            std::io::Read::read_to_end(&mut peer, &mut buf)
                .map(|_| buf.len())
                .ok()
        });
        drop(open_file);
        assert_eq!(
            read,
            [Some(released_total), Some(open_total)],
            "an Invocation ending with a released and an open TCP socket whose peers read nothing \
             yet must leave each peer to read every byte the guest wrote, then the end"
        );
    }

    /// The network `egress` alone makes over the host's own sockets and
    /// resolver, making at most `connection_limit` connections.
    fn host_network(egress: &Egress, connection_limit: Option<usize>) -> Invocation {
        Invocation::new(
            &[egress],
            Arc::new(HostInet),
            Arc::new(HostInet),
            None,
            connection_limit,
        )
        .expect("the endpoints compile")
    }

    /// A new UDP socket `net` connects to `addr` as `cred`.
    fn dial_datagram(
        net: &Invocation,
        cred: &Arc<Cred>,
        addr: Option<SocketAddr>,
    ) -> Result<Arc<UdpSock>, Errno> {
        let sock = UdpSock::create(net, AddressFamily::Inet)?;
        net.connect(cred, sock.as_ref(), addr).map(|()| sock)
    }

    // @behavior NW-018
    #[test]
    fn a_connect_policy_refuses_what_the_endpoints_allow() {
        let (net, cred, stack, connections) = network(&[true, false]);
        let answer = dial(&net, &cred, "127.0.0.1:4567".parse().unwrap());
        let datagram = dial_datagram(&net, &cred, Some("127.0.0.1:4568".parse().unwrap()));
        assert!(
            matches!(answer, Err(Errno::PermissionDenied))
                && matches!(datagram, Err(Errno::PermissionDenied))
                && stack.dials() == 0,
            "a TCP or UDP socket's connect to an address an endpoint admits must refuse with \
             EACCES, dialing nothing, once any entry's connect policy refuses"
        );
        let connections = connections.lock().unwrap();
        assert_eq!(
            (connections[0].clone(), connections.last().cloned()),
            (
                ("127.0.0.1".to_string(), 4567, Protocol::Tcp),
                Some(("127.0.0.1".to_string(), 4568, Protocol::Udp))
            ),
            "a connect policy must see the host the guest named, its port, and its protocol, \
             TCP or UDP"
        );
    }

    // @behavior NW-018
    #[test]
    fn a_connect_every_policy_allows_dials_the_address() {
        let (net, cred, stack, _) = network(&[true, true]);
        let sock =
            dial(&net, &cred, "127.0.0.1:4567".parse().unwrap()).expect("every policy allows");
        settle(&sock);
        assert_eq!(
            stack.dials(),
            1,
            "a socket's connect every connect policy allows must dial the address once"
        );
    }

    // @behavior NW-151
    #[test]
    fn the_hooks_judge_what_the_guest_named_before_its_stack_and_translation() {
        let (net, cred, stack, connections) = network(&[true]);
        let ipv6_error = dial(&net, &cred, "[::1]:4567".parse().unwrap()).err();
        let unmapped_error = dial(&net, &cred, "198.18.5.5:4567".parse().unwrap()).err();
        let sock = UdpSock::new();
        let bind_error = sys_bind(&net, &cred, sock.as_ref(), "[::]:0".parse().unwrap()).err();
        let hosts = connections
            .lock()
            .unwrap()
            .iter()
            .map(|(host, _, _)| host.clone())
            .collect::<Vec<_>>();
        assert_eq!(
            (ipv6_error, unmapped_error, bind_error, hosts, stack.dials()),
            (
                Some(Errno::AddressFamilyNotSupported),
                Some(Errno::PermissionDenied),
                Some(Errno::AddressFamilyNotSupported),
                vec!["::1".to_string(), "198.18.5.5".to_string()],
                0
            ),
            "a socket's connect must show the connect policy an IPv6 address and an unmapped \
             virtual one before answering EAFNOSUPPORT and EACCES, a socket's bind must answer \
             EAFNOSUPPORT for an IPv6 address, and none may dial"
        );
    }

    /// A security module refusing every connect.
    struct RefusesConnects;

    impl SecurityOperations for RefusesConnects {
        fn socket_connect(&self, _connection: &Connection<'_>) -> Result<(), Errno> {
            Err(Errno::PermissionDenied)
        }
    }

    // @behavior NW-019
    #[test]
    fn a_security_module_refuses_before_any_entry_policy() {
        let (net, cred, stack, connections) =
            limited_network(&[true], None, None, &[Arc::new(RefusesConnects)]);
        let answer = dial(&net, &cred, "127.0.0.1:4567".parse().unwrap());
        assert!(
            matches!(answer, Err(Errno::PermissionDenied))
                && connections.lock().unwrap().is_empty()
                && stack.dials() == 0,
            "a Wasm Driver's security module refusing socket_connect must refuse before any \
             entry's connect policy is asked, dialing nothing"
        );
    }

    // @behavior NW-154
    #[test]
    fn a_connect_is_refused_when_the_hosts_own_addresses_cannot_be_read() {
        let stack = Arc::new(ResolvesNames {
            answers: Mutex::new(vec!["8.8.8.8".parse().unwrap()]),
            local_unreadable: true,
            ..ResolvesNames::default()
        });
        let net = resolving_network(vec![tcp("api.example.com", 443)], "", stack.clone());
        let cred = prepare_creds(&[], None);
        let mut at = resolve_virtual_address(&net, "api.example.com");
        at.set_port(443);
        let answer = dial(&net, &cred, at).err();
        assert_eq!(
            (answer, stack.dials.lock().unwrap().len()),
            (Some(Errno::PermissionDenied), 0),
            "a socket's connect must refuse with EACCES, dialing nothing, when the network \
             stack cannot read the host's own addresses, rather than judge the name's \
             addresses as if the host had none"
        );
    }

    /// A stack resolving every name to `8.8.8.8` that does not say the host's
    /// own addresses, counting how often it dials.
    #[derive(Default)]
    struct SaysNoInterfaceAddrs(AtomicUsize);

    impl Stack for SaysNoInterfaceAddrs {
        fn connect(&self, _addr: SocketAddr) -> io::Result<std::net::TcpStream> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(io::ErrorKind::ConnectionRefused.into())
        }
    }

    impl Resolver for SaysNoInterfaceAddrs {
        fn resolve(&self, _name: &str) -> crate::net::Resolving {
            Box::pin(std::future::ready(Ok(vec!["8.8.8.8".parse().unwrap()])))
        }
    }

    // @behavior NW-154
    #[test]
    fn a_connect_is_refused_through_a_stack_that_does_not_say_the_hosts_own_addresses() {
        let stack = Arc::new(SaysNoInterfaceAddrs::default());
        let mut entry = crate::egress::Builder::default();
        entry.endpoint(tcp("api.example.com", 443));
        let egress = Egress::new("names", Arc::new(entry)).unwrap();
        let net = Invocation::for_egress(
            &egress,
            stack.clone(),
            Arc::new(crate::net::HyperOutbound::through(&crate::net::HostInet)),
        );
        let cred = prepare_creds(&[], None);
        let mut at = resolve_virtual_address(&net, "api.example.com");
        at.set_port(443);
        let answer = dial(&net, &cred, at).err();
        assert_eq!(
            (answer, stack.0.load(Ordering::SeqCst)),
            (Some(Errno::PermissionDenied), 0),
            "a socket's connect through a network stack that leaves the host's own addresses \
             unsaid must refuse with EACCES, dialing nothing, as one that cannot read them does"
        );
    }

    // @behavior NW-025
    #[test]
    fn a_name_connects_through_its_virtual_address_to_where_its_endpoint_leads() {
        let stack = Arc::new(ResolvesNames {
            answers: Mutex::new(vec![
                "127.0.0.1".parse().unwrap(),
                "10.0.0.1".parse().unwrap(),
                "127.0.0.1".parse().unwrap(),
            ]),
            ..ResolvesNames::default()
        });
        let local = tcp("cache.internal", 6379).with_addresses(vec![Addresses::Local]);
        let net = resolving_network(vec![local, tcp("api.internal", 6379)], "", stack.clone());
        let cred = prepare_creds(&[], None);
        let at = resolve_virtual_addresses(&net, "Cache.Internal.");
        let sock = dial(&net, &cred, at[0]).expect("the endpoint leads there");
        settle(&sock);
        let private_error = dial(&net, &cred, at[1]).err();
        let public_only = resolve_virtual_addresses(&net, "api.internal");
        let local_error = dial(&net, &cred, public_only[0]).err();
        assert_eq!(
            (
                at,
                stack.dials.lock().unwrap().clone(),
                private_error,
                local_error
            ),
            (
                vec![
                    "198.18.0.0:6379".parse().unwrap(),
                    "198.18.0.1:6379".parse().unwrap()
                ],
                vec!["127.0.0.1:6379".parse().unwrap()],
                Some(Errno::PermissionDenied),
                Some(Errno::PermissionDenied)
            ),
            "a name's lookup must hand out one virtual address for each real address, one for \
             a real address its resolver repeats, and a \
             connect to one must dial only the real address it stands for, refusing one its \
             endpoint's addresses do not lead to, as an endpoint leading only to public \
             addresses refuses a local one"
        );
    }

    // @behavior NW-026
    #[test]
    fn a_virtual_address_no_lookup_handed_out_is_refused() {
        let net = resolving_network(vec![tcp("cache.internal", 6379)], "", Arc::default());
        let cred = prepare_creds(&[], None);
        assert!(
            matches!(
                dial(&net, &cred, "198.18.0.9:6379".parse().unwrap()),
                Err(Errno::PermissionDenied)
            ),
            "a connect to a virtual address no lookup handed out must be refused as EACCES"
        );
    }

    // @behavior NW-027
    #[test]
    fn a_connect_dials_what_the_lookup_answered_never_resolving_again() {
        let stack = Arc::new(ResolvesNames {
            answers: Mutex::new(vec!["10.0.0.1".parse().unwrap()]),
            ..ResolvesNames::default()
        });
        let private = tcp("cache.internal", 6379).with_addresses(vec![Addresses::Private]);
        let net = resolving_network(vec![private], "", stack.clone());
        let at = resolve_virtual_address(&net, "cache.internal");
        *stack.answers.lock().unwrap() = vec!["127.0.0.1".parse().unwrap()];
        let cred = prepare_creds(&[], None);
        let sock = dial(&net, &cred, at).expect("the endpoint leads there");
        settle(&sock);
        assert_eq!(
            (
                stack.lookups.load(Ordering::SeqCst),
                stack.dials.lock().unwrap().clone()
            ),
            (1, vec!["10.0.0.1:6379".parse().unwrap()]),
            "a connect to a virtual address must dial the address its lookup answered, never \
             resolving the name again"
        );
    }

    // @behavior NW-028
    #[test]
    fn the_hosts_own_address_is_local_whatever_registry_classes_it() {
        let own: IpAddr = "93.184.216.34".parse().unwrap();
        let stack = Arc::new(ResolvesNames {
            answers: Mutex::new(vec![own]),
            local: vec![own],
            ..ResolvesNames::default()
        });
        let net = resolving_network(vec![tcp("api.example.com", 6379)], "", stack.clone());
        let at = resolve_virtual_address(&net, "api.example.com");
        let cred = prepare_creds(&[], None);
        assert!(
            matches!(dial(&net, &cred, at), Err(Errno::PermissionDenied))
                && stack.dials.lock().unwrap().is_empty(),
            "a name resolving to the host's own public address must be refused by an endpoint \
             leading only to public addresses, since the host's addresses are local"
        );
    }

    // @behavior NW-054
    #[test]
    fn a_datagram_stream_passes_only_a_udp_endpoint() {
        let peer = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = peer.local_addr().unwrap().port();
        let udp = Endpoint::new("127.0.0.1", port)
            .unwrap()
            .with_protocol(Protocol::Udp);
        let tcp_only = tcp("127.0.0.2", port);
        let egress = Egress::new(
            "dgram",
            Arc::new({
                let mut entry = crate::egress::Builder::default();
                entry.endpoint(udp).endpoint(tcp_only);
                entry
            }),
        )
        .unwrap();
        let net = Invocation::for_egress(
            &egress,
            Arc::new(crate::net::HostInet),
            Arc::new(crate::net::HyperOutbound::through(&crate::net::HostInet)),
        );
        let cred = prepare_creds(&[], None);
        let sock = dial_datagram(&net, &cred, Some(peer.local_addr().unwrap()));
        let result = dial_datagram(
            &net,
            &cred,
            Some(format!("127.0.0.2:{port}").parse().unwrap()),
        );
        if let Ok(sock) = &sock {
            crate::net::ProtoOps::release(&**sock);
        }
        assert!(
            sock.is_ok() && matches!(result, Err(Errno::PermissionDenied)),
            "a UDP socket's connect must pass an address a udp endpoint names and refuse one \
             only a tcp endpoint names"
        );
    }
}
