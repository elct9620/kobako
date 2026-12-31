//! The L7 proxy the guest's HTTP requests pass, as an egress proxy such as
//! Envoy judges a request beside the kernel's rules: the socket hooks and
//! its own ruleset on the authority, each entry's request policies, and the
//! header rewrites and credentials bound to its own endpoints, as Envoy's
//! header mutation and credential injector. It runs in the Invocation's
//! namespace, and its upstream passes that namespace's socket layer again.

use std::sync::Arc;

use super::Namespace;
use super::connections::{ConnectionBudget, OpenConnections};
use super::http::{
    Exchange, HttpError, HyperOutbound, Outbound, OutgoingRequest, join_authority, split_authority,
    to_origin_form,
};
use super::lookup::Resolver;
use super::nameserver::{ResolvePolicy, resolve_allows};
use super::socket::{AddressFamily, check_family};
use super::trace::trace_deny_access;
use super::transport::Connector;
use crate::cred::Cred;
use crate::egress::{
    Connection, Credential, DenyReason, Endpoint, EntryError, HeaderEdit, HeaderRewrite, Host,
    Protocol, Request, Ruleset, Scheme, Secret,
};
use crate::header::{FieldError, is_token, to_field_name, to_field_value};
use crate::policy::Policy;
use crate::trace::{EXCEPTION, Key, Span, SpanId, Value};

/// One entry's request policy.
pub(crate) type RequestPolicy = Arc<dyn for<'a> Policy<Request<'a>>>;

/// One entry's own endpoints, and the header rewrites and credentials bound
/// to them.
pub(crate) struct Binding {
    pub(crate) endpoints: Vec<Endpoint>,
    pub(crate) headers: Vec<Arc<dyn HeaderRewrite>>,
    pub(crate) credentials: Vec<Arc<dyn Credential>>,
}

/// A binding with its endpoints compiled.
struct CompiledBinding {
    rules: Ruleset,
    headers: Vec<Arc<dyn HeaderRewrite>>,
    credentials: Vec<Arc<dyn Credential>>,
}

/// What judges a request at layer 7 and sends it: the namespace whose rules
/// judge reach and whose socket layer it dials through, the Resolver it asks
/// upstream, the entries' `resolve` policies on a named authority and their
/// request policies, the header rewrites and credentials bound to each
/// entry's own endpoints, and the seam that sends.
pub struct L7Proxy {
    net: Arc<Namespace>,
    resolver: Arc<dyn Resolver>,
    resolve: Vec<ResolvePolicy>,
    request: Vec<RequestPolicy>,
    /// Each entry's own endpoints and what is bound to them.
    bindings: Vec<CompiledBinding>,
    outbound: Arc<dyn Outbound>,
}

impl L7Proxy {
    /// The proxy running in `net`, asking `resolver` upstream, judging by
    /// `resolve` and `request`, binding each entry's header rewrites and
    /// credentials to its own endpoints, and sending through kobako's own
    /// seam; refused for an endpoint a binding's ruleset cannot compile.
    pub(crate) fn new(
        net: Arc<Namespace>,
        resolver: Arc<dyn Resolver>,
        resolve: Vec<ResolvePolicy>,
        request: Vec<RequestPolicy>,
        bindings: impl IntoIterator<Item = Binding>,
    ) -> Result<Self, EntryError> {
        let bindings = bindings
            .into_iter()
            .filter(|binding| !binding.headers.is_empty() || !binding.credentials.is_empty())
            .map(|binding| {
                Ok(CompiledBinding {
                    rules: Ruleset::new(binding.endpoints)?,
                    headers: binding.headers,
                    credentials: binding.credentials,
                })
            })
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
    /// - one a bound header rewrite or credential refuses, or whose edits
    ///   `edit` refuses.
    ///
    /// Once the policies admit it, each bound header rewrite reads the
    /// request as the guest sent it, and each bound credential reads it as
    /// the rewrites left it. A TRACE takes no credential, as a request in
    /// clear takes none, since the server echoes what it reads. The request
    /// then dials only where one endpoint allowing it leads, and one binding
    /// each credential it carries. Each rewrite and credential answers here,
    /// on the guest thread, so its time counts against the deadline. Any
    /// refusal answers `Denied`, and nothing is sent. The request is charged
    /// to `open_connections` while open and spends one of `budget` before it
    /// first leaves.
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
        let id = span.as_ref().and_then(Span::id);
        let outcome = self.start(cred, request, open_connections, budget, id);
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
    format!(
        "{}://{}{}",
        request.scheme.as_str(),
        request.authority,
        request.path_with_query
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
        span: Option<SpanId>,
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
        let deny = |reason| {
            trace_deny_access(reason, &host, Some((port, Protocol::Http)));
            HttpError::Denied
        };
        let connection = Connection::new(&host, port, Protocol::Http);
        cred.security_socket_connect(&connection)
            .map_err(|_| deny(DenyReason::Policy))?;
        // A literal the socket hooks passed meets the ruleset as itself where
        // the request does, below; one of a family no socket has reaches
        // nothing, as a socket's `connect4` answers it.
        match destination {
            Host::Address(ip) => {
                check_family(AddressFamily::of(ip)).map_err(|_| HttpError::Denied)?;
            }
            Host::Name(ref name) if !resolve_allows(&self.resolve, name) => {
                return Err(deny(DenyReason::Policy));
            }
            Host::Name(_) => {}
        }
        let (path, query) = match request.path_with_query.split_once('?') {
            Some((path, query)) => (path.to_string(), Some(query.to_string())),
            None => (request.path_with_query.clone(), None),
        };
        let method = request.method.clone();
        let scheme = request.scheme.as_str();
        let body = request.body.finished_bytes();
        let base = Request::new((&host, port), &method, scheme, &path, &[])
            .with_query(query.as_deref())
            .with_body(body.as_deref());
        let sent = view_of(&request.headers);
        let ruleset = self
            .net
            .ruleset()
            .narrow_to_request(&destination, port, &method, &path)
            .map_err(deny)?;
        if !self.admits(&Request {
            headers: &sent,
            ..base
        }) {
            return Err(deny(DenyReason::Policy));
        }
        // Each must lead to the address dialed: the endpoints allowing the
        // request, and those binding each credential it carries.
        let mut rulesets = vec![ruleset];
        let mut edits = Edits::default();
        for binding in &self.bindings {
            if !binding.rules.rewrites(&destination, port, &method, &path) {
                continue;
            }
            for rewrite in &binding.headers {
                let answer = rewrite
                    .call(&Request {
                        headers: &sent,
                        ..base
                    })
                    .map_err(|_| HttpError::Denied)?;
                edits.rewrite(answer)?;
            }
        }
        request.headers = edits.applied_to(std::mem::take(&mut request.headers));
        if request.scheme == Scheme::Https && !is_trace {
            let rewritten = view_of(&request.headers);
            for binding in &self.bindings {
                let Some(ruleset) =
                    binding
                        .rules
                        .narrow_to_credential(request.scheme, &host, port, &method, &path)
                else {
                    continue;
                };
                let written = edits.credentials.len();
                for credential in &binding.credentials {
                    let answer = credential
                        .call(&Request {
                            headers: &rewritten,
                            ..base
                        })
                        .map_err(|_| HttpError::Denied)?;
                    edits.credential(answer.unwrap_or_default())?;
                }
                if edits.credentials.len() > written {
                    rulesets.push(ruleset);
                }
            }
        }
        request.authority = join_authority(&host, port, request.scheme);
        request.credentials = edits.credentials;
        if is_trace {
            request.body.refuse_content();
        }

        Exchange::start(
            &*self.outbound,
            request,
            |charge| {
                let mut connector = Connector::new(
                    &self.net,
                    rulesets,
                    &self.resolver,
                    budget,
                    destination,
                    port,
                    charge,
                )?;
                connector.span = span;
                Ok(connector)
            },
            open_connections,
        )
    }

    /// Whether every request policy lets `request` leave.
    fn admits(&self, request: &Request<'_>) -> bool {
        self.request.iter().all(|policy| policy.allows(request))
    }
}

/// `headers` as a `Request` holds them.
fn view_of(headers: &[(String, Vec<u8>)]) -> Vec<(&str, &[u8])> {
    headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_slice()))
        .collect()
}

/// What the bound header rewrites and credentials write on one request: each
/// header by one writer only, so no order between writers decides what the
/// server reads.
#[derive(Default)]
struct Edits {
    /// Each name written, lowercase.
    written: Vec<String>,
    /// What the rewrites set or remove, in place of the guest's values.
    rewrites: Vec<(String, Option<Vec<u8>>)>,
    credentials: Vec<(String, Secret)>,
}

impl Edits {
    /// Take one rewrite's edits.
    fn rewrite(&mut self, edits: Vec<(String, HeaderEdit)>) -> Result<(), HttpError> {
        for (name, edit) in edits {
            let name = self.claim(&name)?;
            let value = match edit {
                HeaderEdit::Set(value) => match to_written_value(value.into_bytes())? {
                    Some(value) => Some(value),
                    None => continue,
                },
                HeaderEdit::Remove => None,
            };
            self.rewrites.push((name, value));
        }
        Ok(())
    }

    /// Take one credential's headers.
    fn credential(&mut self, headers: Vec<(String, Secret)>) -> Result<(), HttpError> {
        for (name, secret) in headers {
            let name = self.claim(&name)?;
            if let Some(value) = to_written_value(secret.expose().to_vec())? {
                self.credentials.push((name, Secret::new(value)));
            }
        }
        Ok(())
    }

    /// `name`, lowercase, as one more writer's: refused for a header the
    /// guest may not set, which the seam frames itself, or one another
    /// writer took.
    fn claim(&mut self, name: &str) -> Result<String, HttpError> {
        let name = to_field_name(name).map_err(|_| HttpError::Denied)?;
        if self.written.contains(&name) {
            return Err(HttpError::Denied);
        }
        self.written.push(name.clone());
        Ok(name)
    }

    /// `headers` with every value under a name a rewrite wrote taken out, and
    /// each value it set after them.
    fn applied_to(&self, headers: Vec<(String, Vec<u8>)>) -> Vec<(String, Vec<u8>)> {
        let mut headers = headers
            .into_iter()
            .filter(|(name, _)| !self.rewrites.iter().any(|(written, _)| written == name))
            .collect::<Vec<_>>();
        headers.extend(
            self.rewrites
                .iter()
                .filter_map(|(name, value)| Some((name.clone(), value.clone()?))),
        );
        headers
    }
}

/// A value a rewrite or credential wrote, as sent: the spaces and tabs around
/// it taken off, which RFC 9110 § 5.5 leaves out of a field's value, so what
/// a server echoes is what was sent; the line breaks at its end too, as a
/// value read from a file often ends in one; and `None` for one left empty.
/// One holding a line break before other bytes would split the header, and is
/// refused with any other value no field holds. It is trimmed in place, so a
/// secret leaves no copy behind.
fn to_written_value(mut value: Vec<u8>) -> Result<Option<Vec<u8>>, HttpError> {
    while matches!(value.last(), Some(b'\r' | b'\n' | b' ' | b'\t')) {
        value.pop();
    }
    let blanks = value
        .iter()
        .take_while(|byte| b" \t".contains(byte))
        .count();
    value.drain(..blanks);
    if value.is_empty() {
        return Ok(None);
    }
    to_field_value(value)
        .map(Some)
        .map_err(|_| HttpError::Denied)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use super::super::HostInet;
    use super::super::stack::testing::CountsDials;
    use super::super::testing::{Invocation, ResolvesNames, dial, resolving_network};
    use super::*;
    use crate::Errno;
    use crate::egress::{Builder, Egress, Entry, Name, Placement, Policies};
    use crate::grant::Grant;
    use crate::security::{prepare_creds, restrict_self};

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

        fn credentials(&self) -> Vec<Arc<dyn Credential>> {
            let credential =
                crate::egress::replace(Placement::Bearer, "kobako-token", |_: &Request<'_>| {
                    Ok(None)
                });
            vec![Arc::new(credential.expect("a guest may set the header"))]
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
