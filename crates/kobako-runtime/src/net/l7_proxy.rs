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
use super::socket::{check_family, AddressFamily};
use super::transport::Connector;
use super::Nameserver;
use crate::cred::Cred;
use crate::network::{
    Connection, Credential, Endpoint, EntryError, Host, Network, Protocol, Request, Ruleset,
};
use crate::policy::Policy;
use crate::trace::{Key, Span, Value, EXCEPTION};

/// What judges a request at layer 7 and sends it: the nameserver whose
/// policies judge a named authority, in the namespace whose rules judge
/// reach, the entries' request policies, the credentials bound to each
/// entry's own endpoints, and the seam that sends.
pub struct L7Proxy {
    nameserver: Arc<Nameserver>,
    request: Vec<Arc<dyn for<'a> Policy<Request<'a>>>>,
    /// Each entry's own endpoints and the credentials bound to them.
    bindings: Vec<(Ruleset, Vec<Credential>)>,
    outbound: Arc<dyn Outbound>,
}

impl L7Proxy {
    /// The proxy `entries` make beside `nameserver`, in the namespace that
    /// nameserver runs in, sending through kobako's own seam; refused for an
    /// endpoint a binding's ruleset cannot compile. Each entry comes with the
    /// endpoints it answered when its namespace was made, so its credentials
    /// bind to the very endpoints that judge reach.
    pub fn new<'a>(
        entries: impl IntoIterator<Item = (&'a Network, &'a [Endpoint])>,
        nameserver: Arc<Nameserver>,
    ) -> Result<Self, EntryError> {
        let entries = entries.into_iter().collect::<Vec<_>>();
        let bindings = entries
            .iter()
            .map(|(network, endpoints)| (endpoints, network.credentials()))
            .filter(|(_, credentials)| !credentials.is_empty())
            .map(|(endpoints, credentials)| Ok((Ruleset::new(endpoints.to_vec())?, credentials)))
            .collect::<Result<Vec<_>, EntryError>>()?;
        let request = entries
            .iter()
            .filter_map(|(network, _)| network.policies().request)
            .collect();
        Ok(Self {
            nameserver,
            request,
            bindings,
            outbound: Arc::new(HyperOutbound::new()),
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
            Host::Name(ref name) => self.nameserver.allows(name),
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
                .nameserver
                .net()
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
            |place| {
                Connector::new(
                    self.nameserver.net(),
                    self.nameserver.resolver(),
                    budget,
                    destination,
                    port,
                    place,
                )
            },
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
