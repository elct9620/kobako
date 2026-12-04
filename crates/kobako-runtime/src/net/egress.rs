//! The HTTP layer's own judgment, as an egress proxy makes it beside the
//! kernel's: the socket hooks and the ruleset on the authority, each entry's
//! request policies, and the credentials bound to its own endpoints. It reads
//! the namespace's state and decides at layer 7.

use std::sync::Arc;

use super::credential::{occurrences_of, Swap};
use super::http::{
    is_token, join_authority, split_authority, to_field_name, to_field_value, to_origin_form,
    Exchange, FieldError, HttpError, OutgoingRequest, Scheme,
};
use super::lookup::allows_lookup;
use super::socket::{check_family, AddressFamily};
use super::transport::Connector;
use super::Namespace;
use crate::cred::Cred;
use crate::network::{Connection, Credential, Host, Protocol, Request, Ruleset};
use crate::policy::Policy;
use crate::trace::{Key, Span, Value, EXCEPTION};

/// Send an HTTP request in `net` as `cred`. The socket hooks judge the
/// authority the guest named first, a name passing the `resolve` policies
/// too, and an `http` endpoint must name it at its port; a literal address
/// passes the ruleset as itself, so a virtual one is refused, and an IPv6 one
/// reaches nothing. A header the guest may not set is refused too, so the
/// seam frames every request itself, and each name goes on in lower case,
/// as a request policy reads it. So is each request below:
///
/// - a method that is not a token, which HTTP cannot carry;
/// - a target not in origin form, which a proxy would forward past the
///   judged authority;
/// - CONNECT, which takes no origin form and opens a tunnel no rule judges;
/// - a TRACE with content, which RFC 9110 § 9.3.8 bars; content written
///   once it is sent is refused as `EPIPE`;
/// - a bound credential's header carrying its placeholder more than once.
///
/// A TRACE takes no credential, as a request in clear takes none, since the
/// server echoes what it reads. Any refusal answers `Denied`, and nothing is
/// sent.
///
/// A recorded run traces the request as `net:http_request` from here until
/// the guest lets the exchange go; one that never starts closes at once with
/// its failure.
pub fn send(
    net: &Namespace,
    cred: &Arc<Cred>,
    request: OutgoingRequest,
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
    let outcome = start(net, cred, request);
    if let Some(span) = span {
        match &outcome {
            Ok(exchange) => exchange.trace(span.detach()),
            Err(failed) => span.exit(&[(EXCEPTION, http_exception(*failed))]),
        }
    }
    outcome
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

/// A request's failure as its span records it: the error's kind as the
/// class and as the message, since the error carries no host text.
pub(crate) fn http_exception(failed: HttpError) -> Value {
    Value::exception("HttpError", format!("{failed:?}"))
}

fn start(
    net: &Namespace,
    cred: &Arc<Cred>,
    mut request: OutgoingRequest,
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
    let judged = Host::parse(&host).ok_or(HttpError::Denied)?;
    let host = judged.to_string();
    let connection = Connection::new(&host, port, Protocol::Http);
    if cred.security_socket_connect(&connection).is_err() {
        return Err(HttpError::Denied);
    }
    // A literal the socket hooks passed meets the ruleset as itself where
    // the request does, below; one of a family no socket has reaches
    // nothing, as a socket's `connect4` answers it.
    let reachable = match judged {
        Host::Address(ip) => check_family(AddressFamily::of(ip)).is_ok(),
        Host::Name(ref name) => allows_lookup(net, name),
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
    let proxy = net.egress();
    let admitted = reachable
        && net.ruleset().admits_request(&judged, port, method, path)
        && proxy.admits(&policy_request);
    if !admitted {
        return Err(HttpError::Denied);
    }
    let swaps = match request.scheme {
        Scheme::Https if !is_trace => proxy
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
        net.outbound().clone(),
        request,
        |place| Connector::new(net, judged, port, place),
        net.open_connections(),
    )
}

/// Whether a lenient server reads `method` as `name`, ignoring case as a deny
/// rule is matched, so no spelling escapes what holds for that method.
fn reads_as(method: &str, name: &str) -> bool {
    method.eq_ignore_ascii_case(name)
}

/// The entries' request policies, which judge a request `send` found its
/// authority reachable for, and the credentials it swaps into one.
pub(crate) struct EgressProxy {
    pub(crate) request: Vec<Arc<dyn for<'a> Policy<Request<'a>>>>,
    /// Each entry's own endpoints and the credentials bound to them.
    pub(crate) bindings: Vec<(Ruleset, Vec<Credential>)>,
}

impl EgressProxy {
    /// Whether every request policy lets `request` leave.
    pub(crate) fn admits(&self, request: &Request<'_>) -> bool {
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
    pub(crate) fn swaps_of(
        &self,
        request: &Request<'_>,
        headers: &[(String, Vec<u8>)],
    ) -> Option<Vec<Swap>> {
        let (host, port) = request.authority;
        let mut swaps = Vec::new();
        for (rules, credentials) in &self.bindings {
            if !rules.binds(host, port, request.method, request.path) {
                continue;
            }
            for credential in credentials {
                let header = credential.placement.header();
                let placeholder = credential.placeholder.as_bytes();
                let carried = headers
                    .iter()
                    .filter(|(name, _)| name.eq_ignore_ascii_case(header))
                    .map(|(_, value)| occurrences_of(placeholder, value))
                    .sum::<usize>();
                match carried {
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
