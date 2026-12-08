//! The L7 proxy the guest's HTTP requests pass, as an egress proxy such as
//! Envoy judges a request beside the kernel's rules: the socket hooks and
//! its own ruleset on the authority, each entry's request policies, and the
//! credentials bound to its own endpoints. It runs in the Invocation's
//! namespace, and its upstream passes that namespace's socket layer again.

use std::sync::Arc;

use super::connections::{ConnectionBudget, OpenConnections};
use super::credential::{occurrences_of, Swap};
use super::http::{
    is_token, join_authority, split_authority, to_field_name, to_field_value, to_origin_form,
    Exchange, FieldError, HttpError, HyperOutbound, Outbound, OutgoingRequest, Scheme,
};
use super::lookup::Resolver;
use super::nameserver::{resolve_allows, ResolvePolicy};
use super::socket::{check_family, AddressFamily};
use super::transport::Connector;
use super::Namespace;
use crate::cred::Cred;
use crate::egress::{
    Connection, Credential, Endpoint, EntryError, Host, Protocol, Request, Ruleset,
};
use crate::policy::Policy;
use crate::trace::{Key, Span, Value, EXCEPTION};

/// One entry's request policy.
pub(crate) type RequestPolicy = Arc<dyn for<'a> Policy<Request<'a>>>;

/// What judges a request at layer 7 and sends it: the namespace whose rules
/// judge reach and whose socket layer it dials through, the Resolver it asks
/// upstream, the entries' `resolve` policies on a named authority and their
/// request policies, the credentials bound to each entry's own endpoints,
/// and the seam that sends.
pub struct L7Proxy {
    net: Arc<Namespace>,
    resolver: Arc<dyn Resolver>,
    resolve: Vec<ResolvePolicy>,
    request: Vec<RequestPolicy>,
    /// Each entry's own endpoints and the credentials bound to them.
    bindings: Vec<(Ruleset, Vec<Credential>)>,
    outbound: Arc<dyn Outbound>,
}

impl L7Proxy {
    /// The proxy running in `net`, asking `resolver` upstream, judging by
    /// `resolve` and `request`, binding each entry's credentials to its own
    /// endpoints, and sending through kobako's own seam; refused for an
    /// endpoint a binding's ruleset cannot compile.
    pub(crate) fn new(
        net: Arc<Namespace>,
        resolver: Arc<dyn Resolver>,
        resolve: Vec<ResolvePolicy>,
        request: Vec<RequestPolicy>,
        bindings: impl IntoIterator<Item = (Vec<Endpoint>, Vec<Credential>)>,
    ) -> Result<Self, EntryError> {
        let bindings = bindings
            .into_iter()
            .filter(|(_, credentials)| !credentials.is_empty())
            .map(|(endpoints, credentials)| Ok((Ruleset::new(endpoints)?, credentials)))
            .collect::<Result<Vec<_>, EntryError>>()?;
        let outbound = Arc::new(HyperOutbound::through(&**net.stack()));
        Ok(Self {
            net,
            resolver,
            resolve,
            request,
            bindings,
            outbound,
        })
    }

    /// Send an HTTP request as `cred`. The socket hooks judge the authority
    /// the guest named first, a name passing the `resolve` policies too, and
    /// an `http` endpoint must name it at its port; a literal address passes
    /// the ruleset as itself, so a virtual one is refused, and an IPv6 one
    /// reaches nothing. A header the guest may not set is refused too, so the
    /// seam frames every request itself, and each name goes on in lower case,
    /// as a request policy reads it. So is each request below:
    ///
    /// - a method that is not a token, which HTTP cannot carry;
    /// - a target not in origin form, which a proxy would forward past the
    ///   judged authority;
    /// - CONNECT, which takes no origin form and opens a tunnel no rule
    ///   judges;
    /// - a TRACE with content, which RFC 9110 § 9.3.8 bars; content written
    ///   once it is sent is refused as `EPIPE`;
    /// - a bound credential's header carrying its placeholder more than once.
    ///
    /// A TRACE takes no credential, as a request in clear takes none, since
    /// the server echoes what it reads. Any refusal answers `Denied`, and
    /// nothing is sent. The request holds one of `open_connections`' places
    /// while open and spends one of `budget` before it first leaves.
    ///
    /// A recorded run traces the request as `net:http_request` from here
    /// until the guest lets the exchange go; one that never starts closes at
    /// once with its failure.
    pub fn send(
        &self,
        cred: &Arc<Cred>,
        request: OutgoingRequest,
        open_connections: &Arc<OpenConnections>,
        budget: &Arc<ConnectionBudget>,
    ) -> Result<Arc<Exchange>, HttpError> {
        let span = Span::enter(
            "net:http_request",
            &[
                (
                    Key::Borrowed("method"),
                    Value::text(request.method.as_str()),
                ),
                (Key::Borrowed("url"), Value::text(url_of(&request))),
            ],
        );
        let outcome = self.start(cred, request, open_connections, budget);
        if let Some(span) = span {
            match &outcome {
                Ok(exchange) => exchange.trace(span.detach()),
                Err(error) => span.exit(&[(EXCEPTION, Value::http_exception(*error))]),
            }
        }
        outcome
    }
}

#[cfg(test)]
impl L7Proxy {
    /// This proxy sending through `outbound` in place of kobako's own seam,
    /// so a test sees what it hands the seam.
    pub(crate) fn with_outbound(self, outbound: Arc<dyn Outbound>) -> Self {
        Self { outbound, ..self }
    }
}

/// The URL the guest asked for, as it named it.
fn url_of(request: &OutgoingRequest) -> String {
    let scheme = match request.scheme {
        Scheme::Http => "http",
        Scheme::Https => "https",
    };
    format!(
        "{scheme}://{}{}",
        request.authority, request.path_with_query
    )
}

/// Whether a lenient server reads `method` as `name`, ignoring case as a deny
/// rule is matched, so no spelling escapes what holds for that method.
fn reads_as(method: &str, name: &str) -> bool {
    method.eq_ignore_ascii_case(name)
}

impl L7Proxy {
    fn start(
        &self,
        cred: &Arc<Cred>,
        mut request: OutgoingRequest,
        open_connections: &Arc<OpenConnections>,
        budget: &Arc<ConnectionBudget>,
    ) -> Result<Arc<Exchange>, HttpError> {
        let in_origin_form = to_origin_form(&request.path_with_query).as_deref()
            == Some(request.path_with_query.as_str());
        let is_trace = reads_as(&request.method, "TRACE");
        if !in_origin_form
            || !is_token(&request.method)
            || reads_as(&request.method, "CONNECT")
            || (is_trace && request.body.has_content())
        {
            return Err(HttpError::Denied);
        }
        request.headers = std::mem::take(&mut request.headers)
            .into_iter()
            .map(|(name, value)| Ok((to_field_name(&name)?, to_field_value(value)?)))
            .collect::<Result<_, FieldError>>()
            .map_err(|_| HttpError::Denied)?;
        let (host, port) =
            split_authority(&request.authority, request.scheme).ok_or(HttpError::Denied)?;
        let destination = Host::parse(&host).ok_or(HttpError::Denied)?;
        let host = destination.to_string();
        let connection = Connection::new(&host, port, Protocol::Http);
        if cred.security_socket_connect(&connection).is_err() {
            return Err(HttpError::Denied);
        }
        // A literal the socket hooks passed meets the ruleset as itself where
        // the request does, below; one of a family no socket has reaches
        // nothing, as a socket's `connect4` answers it.
        let reachable = match destination {
            Host::Address(ip) => check_family(AddressFamily::of(ip)).is_ok(),
            Host::Name(ref name) => resolve_allows(&self.resolve, name),
        };
        let path = request
            .path_with_query
            .split_once('?')
            .map_or(request.path_with_query.as_str(), |(path, _)| path);
        let method = request.method.as_str();
        let names = request
            .headers
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>();
        let scheme = match request.scheme {
            Scheme::Http => "http",
            Scheme::Https => "https",
        };
        let policy_request = Request::new((&host, port), method, scheme, path, &names);
        let admitted = reachable
            && self
                .net
                .ruleset()
                .admits_request(&destination, port, method, path)
            && self.admits(&policy_request);
        if !admitted {
            return Err(HttpError::Denied);
        }
        let swaps = match request.scheme {
            Scheme::Https if !is_trace => self
                .swaps_of(&policy_request, &request.headers)
                .ok_or(HttpError::Denied)?,
            Scheme::Https | Scheme::Http => Vec::new(),
        };
        request.authority = join_authority(&host, port, request.scheme);
        request.swaps = swaps;
        if is_trace {
            request.body.refuse_content();
        }

        Exchange::start(
            self.outbound.clone(),
            request,
            |place| Connector::new(&self.net, &self.resolver, budget, destination, port, place),
            open_connections,
        )
    }

    /// Whether every request policy lets `request` leave.
    fn admits(&self, request: &Request<'_>) -> bool {
        self.request.iter().all(|policy| policy.allows(request))
    }

    /// The credentials bound to `request`, one over `https` and no TRACE: an
    /// entry's own endpoint names its exact host and allows it, and the
    /// placement's header carries the placeholder once. `None` is a request to
    /// refuse: one whose header carries a placeholder more than once, as
    /// OpenShell's leaves no second placeholder resolved, so a swap grows a
    /// request by one secret at most; or one whose credential's source could
    /// not answer. Each source answers here, on the guest thread, so its time
    /// counts against the deadline.
    fn swaps_of(&self, request: &Request<'_>, headers: &[(String, Vec<u8>)]) -> Option<Vec<Swap>> {
        let (host, port) = request.authority;
        let mut swaps = Vec::new();
        for (rules, credentials) in &self.bindings {
            if !rules.binds(host, port, request.method, request.path) {
                continue;
            }
            for credential in credentials {
                let header = credential.placement.header();
                let placeholder = credential.placeholder.as_bytes();
                let occurrences = headers
                    .iter()
                    .filter(|(name, _)| name.eq_ignore_ascii_case(header))
                    .map(|(_, value)| occurrences_of(placeholder, value))
                    .sum::<usize>();
                match occurrences {
                    0 => continue,
                    1 => {}
                    _ => return None,
                }
                if let Some(secret) = credential.source.value_of(request).ok()? {
                    swaps.push(Swap {
                        header: header.to_string(),
                        placeholder: placeholder.to_vec(),
                        secret,
                    });
                }
            }
        }
        Some(swaps)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use super::super::stack::testing::CountsDials;
    use super::super::testing::{dial, resolving_network, Invocation, ResolvesNames};
    use super::super::HostInet;
    use super::*;
    use crate::egress::{Builder, Egress, Entry, Name, Placement, Policies};
    use crate::grant::Grant;
    use crate::security::{prepare_creds, restrict_self};
    use crate::Errno;

    /// An http entry for `::1` and `127.0.0.1` with a credential, counting how
    /// often its endpoints are read and its resolve policy is asked; its
    /// connect policy refuses `refused.example`.
    struct CountsReads {
        reads: AtomicUsize,
        resolved: Arc<AtomicUsize>,
        /// Each host the connect policy was asked about.
        judged: Arc<Mutex<Vec<String>>>,
    }

    impl Entry for CountsReads {
        fn endpoints(&self) -> Vec<Endpoint> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            vec![
                Endpoint::new("::1", 4567).unwrap(),
                Endpoint::new("127.0.0.1", 4567).unwrap(),
            ]
        }

        fn policies(&self) -> Policies {
            let resolved = self.resolved.clone();
            let judged = self.judged.clone();
            Policies::default()
                .with_connect_policy(Arc::new(move |connection: &Connection<'_>| {
                    judged.lock().unwrap().push(connection.host.to_string());
                    connection.host != "refused.example"
                }))
                .with_resolve_policy(Arc::new(move |_: &Name<'_>| {
                    resolved.fetch_add(1, Ordering::SeqCst);
                    true
                }))
        }

        fn credentials(&self) -> Vec<Credential> {
            vec![Credential::new(
                Placement::Bearer,
                "kobako-token",
                Arc::new(|_: &Request<'_>| Ok(None)),
            )]
        }
    }

    // @behavior NW-077
    #[test]
    fn a_request_is_judged_once_in_order_and_never_over_ipv6() {
        let entry = Arc::new(CountsReads {
            reads: AtomicUsize::new(0),
            resolved: Arc::default(),
            judged: Arc::default(),
        });
        let egress = Egress::new("watched", entry.clone()).unwrap();
        let net = Invocation::for_egress(
            &egress,
            Arc::new(CountsDials::default()),
            Arc::new(HyperOutbound::through(&HostInet)),
        );
        let cred = restrict_self(&prepare_creds(&[], None), [&Grant::Egress(egress)])
            .expect("every Mount stands");
        let get = |authority: &str| OutgoingRequest::new("GET", Scheme::Http, authority);
        let hooked = net.send(&cred, get("refused.example:4567")).err();
        let ipv6 = net.send(&cred, get("[::1]:4567")).err();
        assert_eq!(
            (
                entry.reads.load(Ordering::SeqCst),
                hooked,
                entry.resolved.load(Ordering::SeqCst),
                ipv6,
                entry.judged.lock().unwrap().clone()
            ),
            (
                1,
                Some(HttpError::Denied),
                0,
                Some(HttpError::Denied),
                vec!["refused.example".to_string(), "::1".to_string()]
            ),
            "a network must read an entry's endpoints once, a guest's request must ask no \
             resolve policy once a connect hook refused, and must let the connect hook judge an \
             IPv6 authority an endpoint names before refusing it, as a socket's connect does"
        );
    }

    // @behavior NW-059
    #[test]
    fn an_invocations_request_spends_its_connection_limit_too() {
        let mut entry = Builder::default();
        entry.endpoint(Endpoint::new("127.0.0.1", 4567).unwrap());
        entry.endpoint(
            Endpoint::new("127.0.0.1", 4568)
                .unwrap()
                .with_protocol(Protocol::Tcp),
        );
        let egress = Egress::new("web", Arc::new(entry)).unwrap();
        let stack = Arc::new(CountsDials::default());
        let net = Invocation::new(&[&egress], stack.clone(), stack.clone(), None, Some(1)).unwrap();
        let cred = prepare_creds(&[], None);
        let mut request = OutgoingRequest::new("GET", Scheme::Http, "127.0.0.1:4567");
        request.path_with_query = "/".to_string();
        let exchange = net.send(&cred, request).expect("the endpoint admits it");
        crate::sched::testing::wait_until(
            "the request answering, so its dial never settled",
            || exchange.response().is_some(),
        );
        let dialed = stack.dials();
        let socket = dial(&net, &cred, "127.0.0.1:4568".parse().unwrap());
        assert_eq!(
            (dialed, socket.err(), stack.dials()),
            (1, Some(Errno::WouldBlock), 1),
            "a socket's connect after an HTTP request spent the Invocation's connection limit of \
             1 must answer EAGAIN and dial nothing"
        );
    }

    // @behavior NW-154
    #[test]
    fn a_request_is_refused_when_the_hosts_own_addresses_cannot_be_read() {
        let stack = Arc::new(ResolvesNames {
            answers: Mutex::new(vec!["8.8.8.8".parse().unwrap()]),
            local_unreadable: true,
            ..ResolvesNames::default()
        });
        let endpoint = Endpoint::new("api.example.com", 80).unwrap();
        let net = resolving_network(vec![endpoint], "", stack.clone());
        let cred = prepare_creds(&[], None);
        let exchange = net
            .send(
                &cred,
                OutgoingRequest::new("GET", Scheme::Http, "api.example.com:80"),
            )
            .expect("the endpoint names the authority");
        let started = Instant::now();
        let answer = loop {
            if let Some(answer) = exchange.response() {
                break answer.err();
            }
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "the request never settles"
            );
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(
            (answer, stack.dials.lock().unwrap().len()),
            (Some(HttpError::Denied), 0),
            "an HTTP request must answer Denied, dialing nothing, when the network stack \
             cannot read the host's own addresses"
        );
    }
}
