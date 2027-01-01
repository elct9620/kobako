//! The egress Grant: one named entry of the outbound rules a Host App hands
//! the guest, which reaches out and never accepts a connection. Each entry
//! is one Grant, so a Context replaces it by its name, as one Mount by its
//! path.

mod builder;
mod credential;
mod ruleset;

use std::borrow::Cow;
use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;

pub use builder::Builder;
pub(crate) use ruleset::Host;
pub(crate) use ruleset::Ruleset;

use crate::certs::load_platform_verifier;
use crate::header::to_field_name;
use crate::policy::Policy;

/// One named entry of the outbound rules, handed over for an Invocation.
#[derive(Clone)]
pub struct Egress {
    name: String,
    entry: Arc<dyn Entry>,
}

impl Egress {
    /// The entry `entry` under `name`, refused for an empty name, which no
    /// Context could replace it by. The host's trust store is read here the
    /// first time, on the Host App's thread.
    pub fn new(name: impl Into<String>, entry: Arc<dyn Entry>) -> Result<Self, EntryError> {
        let name = name.into();
        if name.is_empty() {
            return Err(EntryError("an entry's name must not be empty".to_string()));
        }
        load_platform_verifier();
        Ok(Self { name, entry })
    }

    /// The name a Context replaces this entry by.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What this entry lets the guest reach, as it answers for this
    /// Invocation.
    pub fn endpoints(&self) -> Vec<Endpoint> {
        self.entry.endpoints()
    }

    /// What this entry's policies judge, as it answers for this Invocation.
    pub fn policies(&self) -> Policies {
        self.entry.policies()
    }

    /// The header rewrites this entry applies to requests bound to its own
    /// endpoints, as it answers for this Invocation.
    pub fn headers(&self) -> Vec<Arc<dyn HeaderRewrite>> {
        self.entry.headers()
    }

    /// The credentials that set headers on requests bound to this entry's
    /// own endpoints, as it answers for this Invocation.
    pub fn credentials(&self) -> Vec<Arc<dyn Credential>> {
        self.entry.credentials()
    }
}

/// What a Host App's entry plays. Each role defaults to nothing, so an entry
/// answers only the roles it plays.
pub trait Entry: Send + Sync {
    /// What the guest may reach through this entry.
    fn endpoints(&self) -> Vec<Endpoint> {
        Vec::new()
    }

    /// The hooks this entry's policies answer; one it leaves out has no
    /// opinion.
    fn policies(&self) -> Policies {
        Policies::default()
    }

    /// The header rewrites applied to a request bound to this entry's own
    /// endpoints.
    fn headers(&self) -> Vec<Arc<dyn HeaderRewrite>> {
        Vec::new()
    }

    /// The credentials that set headers on a request bound to this entry's
    /// own endpoints.
    fn credentials(&self) -> Vec<Arc<dyn Credential>> {
        Vec::new()
    }
}

/// A value the Host App hands no guest, its `Debug` a mask and its bytes zeroed
/// as it drops.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Vec<u8>);

impl Secret {
    pub fn new(value: impl Into<Vec<u8>>) -> Self {
        Self(value.into())
    }

    /// The bytes, for the one header they are set in.
    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(**)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.0);
    }
}

/// Where `replace` finds its placeholder: the `authorization` header as a
/// bearer token or a basic pair, or one named header, as OpenShell's
/// `auth_style`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Placement {
    Bearer,
    Basic,
    /// A header by its name, matched in any case.
    Header(String),
}

impl Placement {
    /// The header the placeholder sits in.
    pub fn header(&self) -> &str {
        match self {
            Placement::Bearer | Placement::Basic => "authorization",
            Placement::Header(name) => name,
        }
    }
}

/// What rewrites the headers of a request bound to its entry's own endpoints,
/// over HTTP or HTTPS, as Envoy's header mutation does. Its values are no
/// secret, so it rewrites a TRACE too.
pub trait HeaderRewrite: Send + Sync {
    /// The edits for `request`, each a header name and what to do with it,
    /// or `RewriteError` to refuse the request.
    fn call(&self, request: &Request<'_>) -> Result<Vec<(String, HeaderEdit)>, RewriteError>;
}

impl<F> HeaderRewrite for F
where
    F: Fn(&Request<'_>) -> Result<Vec<(String, HeaderEdit)>, RewriteError> + Send + Sync,
{
    fn call(&self, request: &Request<'_>) -> Result<Vec<(String, HeaderEdit)>, RewriteError> {
        self(request)
    }
}

/// What a rewrite does with one header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeaderEdit {
    /// The value sent in place of every value the guest sent.
    Set(String),
    /// Send none of the guest's values.
    Remove,
}

/// A rewrite that refuses its request, which leaves nowhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RewriteError;

/// What sets secret headers on a request bound to its entry's own endpoints
/// over HTTPS as the request leaves, as Envoy's credential injector does. It
/// is never asked for a TRACE, whose server echoes what it reads. Caching and
/// refresh are its own.
pub trait Credential: Send + Sync {
    /// The headers to set for `request`, as the rewrites left it, each in
    /// place of every value the guest sent; `None` to set none; or
    /// `CredentialUnavailable` to refuse the request.
    fn call(
        &self,
        request: &Request<'_>,
    ) -> Result<Option<Vec<(String, Secret)>>, CredentialUnavailable>;
}

impl<F> Credential for F
where
    F: Fn(&Request<'_>) -> Result<Option<Vec<(String, Secret)>>, CredentialUnavailable>
        + Send
        + Sync,
{
    fn call(
        &self,
        request: &Request<'_>,
    ) -> Result<Option<Vec<(String, Secret)>>, CredentialUnavailable> {
        self(request)
    }
}

/// A credential that failed to answer, so its request leaves nowhere rather
/// than unauthenticated, as Envoy's credential injector and OpenShell refuse
/// a request whose credential they could not resolve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CredentialUnavailable;

/// The credential replacing `placeholder` in the header `placement` names
/// with the value `source` answers, as OpenShell's egress proxy does. It asks
/// `source` only when the header carries the placeholder once: it sets
/// nothing for a request carrying none, and refuses one carrying more, as
/// OpenShell leaves no second placeholder resolved, so a request grows by one
/// secret at most. A basic pair is decoded to find the placeholder and
/// encoded again. An empty placeholder, or a header the guest may not set, is
/// refused, as no request could carry it.
pub fn replace<F>(
    placement: Placement,
    placeholder: impl Into<String>,
    source: F,
) -> Result<impl Credential, EntryError>
where
    F: Fn(&Request<'_>) -> Result<Option<Secret>, CredentialUnavailable> + Send + Sync + 'static,
{
    let placeholder = placeholder.into();
    if placeholder.is_empty() {
        return Err(EntryError("a credential's placeholder is empty".into()));
    }
    to_field_name(placement.header()).map_err(|_| {
        EntryError(format!(
            "a credential's header is one the guest may not set: {}",
            placement.header()
        ))
    })?;
    Ok(credential::Replace::new(placement, placeholder, source))
}

/// An entry's policies, one hook per decision point, as an LSM registers a
/// hook per kind of object. A policy only narrows what the endpoints allow.
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct Policies {
    /// Asked at each lookup.
    pub resolve: Option<Arc<dyn for<'a> Policy<Name<'a>>>>,
    /// Asked at each connect.
    pub connect: Option<Arc<dyn for<'a> Policy<Connection<'a>>>>,
    /// Asked at each HTTP request.
    pub request: Option<Arc<dyn for<'a> Policy<Request<'a>>>>,
}

/// One HTTP request the guest sends, as the `request?` hook, a header
/// rewrite, and a credential read it: the authority, method, scheme, path,
/// and query it named, its headers, and its body when the guest finished it
/// before the request left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Request<'a> {
    /// The host, lowercase, and the port.
    pub authority: (&'a str, u16),
    /// As the guest sent it, since a method is case-sensitive.
    pub method: &'a str,
    /// `http` or `https`.
    pub scheme: &'a str,
    /// The path, with no query.
    pub path: &'a str,
    /// The query, without its `?`.
    pub query: Option<&'a str>,
    /// Each header as its name, lowercase, and its value, in the order sent;
    /// a name the guest sent twice stands twice.
    pub headers: &'a [(&'a str, &'a [u8])],
    /// The body, only when the guest finished it within one socket buffer,
    /// 64 KiB, before the request left.
    pub body: Option<&'a [u8]>,
}

impl<'a> Request<'a> {
    /// The request with no query and no body.
    pub fn new(
        authority: (&'a str, u16),
        method: &'a str,
        scheme: &'a str,
        path: &'a str,
        headers: &'a [(&'a str, &'a [u8])],
    ) -> Self {
        Self {
            authority,
            method,
            scheme,
            path,
            query: None,
            headers,
            body: None,
        }
    }

    /// This request with `query`, written without its `?`.
    pub fn with_query(self, query: Option<&'a str>) -> Self {
        Self { query, ..self }
    }

    /// This request with the body the guest finished.
    pub fn with_body(self, body: Option<&'a [u8]>) -> Self {
        Self { body, ..self }
    }
}

impl Policies {
    /// These policies with `policy` judging each lookup.
    pub fn with_resolve_policy(self, policy: Arc<dyn for<'a> Policy<Name<'a>>>) -> Self {
        Self {
            resolve: Some(policy),
            ..self
        }
    }

    /// These policies with `policy` judging each connect.
    pub fn with_connect_policy(self, policy: Arc<dyn for<'a> Policy<Connection<'a>>>) -> Self {
        Self {
            connect: Some(policy),
            ..self
        }
    }

    /// These policies with `policy` judging each HTTP request.
    pub fn with_request_policy(self, policy: Arc<dyn for<'a> Policy<Request<'a>>>) -> Self {
        Self {
            request: Some(policy),
            ..self
        }
    }
}

/// One name the guest asks to look up, as the `resolve?` hook judges it:
/// lowercase, with no trailing dot, and an IDN as its A-label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Name<'a> {
    pub name: &'a str,
}

impl<'a> Name<'a> {
    pub fn new(name: &'a str) -> Self {
        Self { name }
    }
}

/// One connection the guest asks for, as the socket hooks judge it: the host
/// it named, its port, and its protocol. The host is what the guest named, a
/// name or a literal address, never a real address it resolved to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Connection<'a> {
    pub host: &'a str,
    pub port: u16,
    pub protocol: Protocol,
}

impl<'a> Connection<'a> {
    pub fn new(host: &'a str, port: u16, protocol: Protocol) -> Self {
        Self {
            host,
            port,
            protocol,
        }
    }
}

/// What the guest may reach: a host, a port, a protocol, and where the host's
/// name may lead.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Endpoint {
    /// An exact name, an address, a CIDR, `*.example.com` for every name
    /// beneath one, or `*` for every name. A wildcard holds no literal
    /// address, so a rule on it says nothing of one another endpoint opens.
    pub host: String,
    pub port: u16,
    pub protocol: Protocol,
    /// Where the host's name may lead.
    pub addresses: Vec<Addresses>,
    /// For an `http` endpoint, the methods and paths it allows and denies;
    /// with none, it allows every request. Any other protocol takes none.
    pub rules: Vec<HttpRule>,
}

/// One rule an `http` endpoint judges a request by: a method, or any, and a
/// path pattern, where `*` stands for any text within one segment and `**`
/// for any number of segments. The character is written `%2A`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct HttpRule {
    /// What the rule does with a request it matches.
    pub action: Action,
    /// Uppercase, or `None` for any method.
    pub method: Option<String>,
    pub path: String,
}

/// What an `HttpRule` does with a request it matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Allow,
    Deny,
}

impl HttpRule {
    /// A rule taking `action` on `method`, or any, on paths `path` matches.
    pub fn new(action: Action, method: Option<&str>, path: impl Into<String>) -> Self {
        Self {
            action,
            method: method.map(str::to_ascii_uppercase),
            path: path.into(),
        }
    }

    /// Refuse a rule that matches nothing its writer meant, since a denial of
    /// nothing would let through what it was written to refuse: a path that
    /// starts with neither `/` nor a segment of `**`, holds a `?` or a `#`,
    /// which no path does, or a `**` amid a segment, which reaches past none; or
    /// a method that is `*` or no HTTP token. A path of `*` would take only the
    /// empty text before a request's first `/`.
    pub fn validate(&self) -> Result<(), EntryError> {
        let path = &self.path;
        if !path.starts_with('/') && path.split('/').next() != Some("**") {
            return Err(EntryError(format!(
                "a rule's path must start with /, or with ** as a segment, got {path:?}"
            )));
        }
        if path.contains(['?', '#']) {
            return Err(EntryError(format!(
                "a rule's path must hold no query or fragment, got {path:?}"
            )));
        }
        if path
            .split('/')
            .any(|segment| segment != "**" && segment.contains("**"))
        {
            return Err(EntryError(format!(
                "a rule's path must hold ** only as a whole segment, got {path:?}"
            )));
        }
        match self.method.as_deref() {
            Some("*") => Err(EntryError(
                "a rule's method must name one, or be left out for any, got \"*\"".to_string(),
            )),
            Some(method) if hyper::Method::from_bytes(method.as_bytes()).is_err() => {
                Err(EntryError(format!(
                    "a rule's method must be an HTTP token, got {method:?}"
                )))
            }
            _ => Ok(()),
        }
    }

    /// Whether this rule speaks to `method` on `path`, the method in its own
    /// case, as RFC 9110 holds a method case-sensitive.
    pub(crate) fn matches(&self, method: &str, path: &str) -> bool {
        self.method.as_deref().is_none_or(|own| own == method)
            && glob_matches(&self.path, path, |segment| segment.as_bytes().into())
    }

    /// Whether this rule speaks to `method` on `path` as a lenient server
    /// routes it, each segment percent-decoded, ignoring case and a trailing
    /// slash, so that a deny refuses every spelling such a server serves as
    /// the denied method and path. The slash is read as written too, since a
    /// `*` takes the empty segment after it.
    pub(crate) fn matches_leniently(&self, method: &str, path: &str) -> bool {
        fn trim_trailing_slash(path: &str) -> &str {
            match path.strip_suffix('/') {
                Some(rest) if !rest.is_empty() => rest,
                _ => path,
            }
        }
        self.method
            .as_deref()
            .is_none_or(|own| own.eq_ignore_ascii_case(method))
            && [path, trim_trailing_slash(path)].iter().any(|path| {
                glob_matches(trim_trailing_slash(&self.path), path, |segment| {
                    percent_encoding::percent_decode_str(segment)
                        .map(|byte| byte.to_ascii_lowercase())
                        .collect()
                })
            })
    }
}

/// One segment of a rule's path pattern.
enum PatternSegment<'a> {
    /// `**`, which takes any number of segments.
    AnyNumber,
    /// The texts a segment holds in turn, the first and those after each `*`,
    /// any text standing between two, so a lone `*` is two empty ones.
    Texts(Cow<'a, [u8]>, Vec<Cow<'a, [u8]>>),
}

impl<'a> PatternSegment<'a> {
    /// `own`, each text in it as `read` reads one. It is split before it is
    /// read, so an encoded star stays the character.
    fn new(own: &'a str, read: fn(&'a str) -> Cow<'a, [u8]>) -> Self {
        match own {
            "**" => Self::AnyNumber,
            _ => {
                let mut texts = own.split('*').map(read);
                Self::Texts(texts.next().unwrap_or_default(), texts.collect())
            }
        }
    }
}

/// Whether `segment` holds `first` and then `others` in turn, from its start
/// to its end. Each is taken where it first stands, so it is read once for
/// each.
fn holds_in_turn(first: &[u8], others: &[Cow<'_, [u8]>], segment: &[u8]) -> bool {
    let Some((last, between)) = others.split_last() else {
        return first == segment;
    };
    let Some(mut rest) = segment
        .strip_prefix(first)
        .and_then(|rest| rest.strip_suffix(&**last))
    else {
        return false;
    };
    between.iter().all(|text| {
        let position = (0..=rest.len()).find(|&at| rest[at..].starts_with(text));
        position.is_some_and(|at| {
            rest = &rest[at + text.len()..];
            true
        })
    })
}

/// Whether `path` fits `pattern`, segment by segment as `read` reads each, as
/// a path glob does: `**` takes any number of segments, and a `*` any text
/// within one. It reads both once, going back only to the last `**`, as
/// wildcard matching does, so a path the guest names costs at most its length
/// times the pattern's.
fn glob_matches<'a>(pattern: &'a str, path: &'a str, read: fn(&'a str) -> Cow<'a, [u8]>) -> bool {
    let pattern = pattern
        .split('/')
        .map(|own| PatternSegment::new(own, read))
        .collect::<Vec<_>>();
    let path = path.split('/').map(read).collect::<Vec<_>>();
    let (mut at, mut segment) = (0, 0);
    // Where the pattern resumes past its last `**`, and the path segment
    // that `**` takes up to.
    let mut last_any: Option<(usize, usize)> = None;
    while segment < path.len() {
        match pattern.get(at) {
            Some(PatternSegment::AnyNumber) => {
                last_any = Some((at + 1, segment));
                at += 1;
            }
            Some(PatternSegment::Texts(first, others))
                if holds_in_turn(first, others, &path[segment]) =>
            {
                at += 1;
                segment += 1;
            }
            _ => match last_any {
                Some((back_at, back_segment)) => {
                    last_any = Some((back_at, back_segment + 1));
                    at = back_at;
                    segment = back_segment + 1;
                }
                None => return false,
            },
        }
    }
    pattern[at..]
        .iter()
        .all(|own| matches!(own, PatternSegment::AnyNumber))
}

/// Refuse port zero, which no connection reaches.
fn ensure_nonzero_port(host: &str, port: u16) -> Result<(), EntryError> {
    if port == 0 {
        return Err(EntryError(format!(
            "an endpoint's port must not be zero, got {host}:0"
        )));
    }
    Ok(())
}

impl Endpoint {
    /// An endpoint at `host` and `port`, speaking HTTP and leading only to
    /// public addresses, refused for an empty host or port zero, which no
    /// connection reaches.
    pub fn new(host: impl Into<String>, port: u16) -> Result<Self, EntryError> {
        let host = host.into();
        if host.is_empty() {
            return Err(EntryError(
                "an endpoint's host must not be empty".to_string(),
            ));
        }
        ensure_nonzero_port(&host, port)?;
        Ok(Self {
            host,
            port,
            protocol: Protocol::Http,
            addresses: vec![Addresses::Public],
            rules: Vec::new(),
        })
    }

    /// This endpoint speaking `protocol`.
    pub fn with_protocol(self, protocol: Protocol) -> Self {
        Self { protocol, ..self }
    }

    /// This endpoint leading to `addresses`.
    pub fn with_addresses(self, addresses: Vec<Addresses>) -> Self {
        Self { addresses, ..self }
    }

    /// This endpoint judging each request by `rules`.
    pub fn with_rules(self, rules: Vec<HttpRule>) -> Self {
        Self { rules, ..self }
    }
}

/// What an endpoint speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Protocol {
    Http,
    Tcp,
    Udp,
}

impl Protocol {
    /// The protocol as an endpoint spells it.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Tcp => "tcp",
            Self::Udp => "udp",
        }
    }
}

/// Why egress refused an access, as Linux's `skb_drop_reason` says why a
/// packet was dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DenyReason {
    /// No endpoint names the host at that port and protocol.
    Endpoint,
    /// An endpoint names the host, and none of its rules allows the request.
    Rule,
    /// A rule denies the request.
    Denied,
    /// An endpoint names the host, whose address none lets it lead to.
    Address,
    /// A policy refuses what the rules may allow.
    Policy,
}

impl DenyReason {
    /// The reason as a trace shows it.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Endpoint => "endpoint",
            Self::Rule => "rule",
            Self::Denied => "denied",
            Self::Address => "address",
            Self::Policy => "policy",
        }
    }
}

/// Whether a request travels in clear or over TLS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Scheme {
    Http,
    Https,
}

impl Scheme {
    /// The scheme as a URL spells it.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
        }
    }
}

/// Where an endpoint's name may lead: an address set, or a CIDR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Addresses {
    /// Globally routable unicast.
    Public,
    /// RFC 1918, CGNAT, and ULA.
    Private,
    /// Loopback and the host's own addresses.
    Local,
    /// The addresses within a prefix.
    Cidr(IpAddr, u8),
}

impl Addresses {
    /// The CIDR `address/prefix` text spells, as an endpoint's host reads
    /// one; `None` for text that spells none, or a prefix past its address.
    pub fn from_cidr(text: &str) -> Option<Self> {
        let (ip, prefix) = ruleset::parse_cidr(text)?.ok()?;
        Some(Self::Cidr(ip, prefix))
    }
}

/// An entry or an endpoint no connection could follow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryError(String);

impl fmt::Display for EntryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for EntryError {}

#[cfg(test)]
mod tests {
    use super::*;

    // @behavior NW-007
    #[test]
    fn an_endpoint_reaches_http_and_public_addresses_unless_written_otherwise() {
        let endpoint = Endpoint::new("api.example.com", 443).expect("a host and a port stand");
        assert_eq!(
            (endpoint.protocol, endpoint.addresses),
            (Protocol::Http, vec![Addresses::Public]),
            "Endpoint::new with only a host and a port must speak HTTP and lead to the public set"
        );
    }

    // @behavior NW-322
    #[test]
    fn a_credential_no_request_could_carry_is_refused() {
        let is_valid = |placement, placeholder: &str| {
            replace(placement, placeholder, |_: &Request<'_>| Ok(None)).is_ok()
        };
        let header = |name: &str| Placement::Header(name.into());
        assert_eq!(
            [
                is_valid(Placement::Bearer, "token"),
                is_valid(header("X-Api-Key"), "token"),
                is_valid(Placement::Bearer, ""),
                is_valid(header("Host"), "token"),
                is_valid(header("x api key"), "token"),
                is_valid(header(""), "token"),
            ],
            [true, true, false, false, false, false],
            "egress::replace must refuse an empty placeholder and a header the guest may not set, \
             since no request could carry the placeholder there"
        );
    }

    // @behavior NW-008
    #[test]
    fn a_cidr_reads_as_an_endpoints_host_reads_one() {
        let v4: IpAddr = "10.0.0.0".parse().expect("a literal address");
        let v6: IpAddr = "fd00::".parse().expect("a literal address");
        assert_eq!(
            [
                "10.0.0.0/8",
                "fd00::/128",
                "10.0.0.0/33",
                "net/8",
                "10.0.0.0",
                "10.0.0.0/x"
            ]
            .map(Addresses::from_cidr),
            [
                Some(Addresses::Cidr(v4, 8)),
                Some(Addresses::Cidr(v6, 128)),
                None,
                None,
                None,
                None
            ],
            "an endpoint's addresses must take a CIDR whose prefix fits its address, and no \
             other text"
        );
    }

    // @behavior NW-157
    #[test]
    fn a_rule_of_several_wildcards_judges_a_long_path_at_once() {
        let rule = HttpRule::new(Action::Allow, None, "/**/**/**/x");
        let path = "/a".repeat(32_767);
        let start = std::time::Instant::now();
        let fits = rule.matches("GET", &path);
        assert!(
            !fits && start.elapsed() < std::time::Duration::from_secs(1),
            "a rule /**/**/**/x must refuse a 32767-segment path that ends elsewhere within a \
             second, not after {:?}",
            start.elapsed()
        );
    }

    // @behavior NW-008
    #[test]
    fn an_endpoint_with_an_empty_host_or_port_zero_is_refused() {
        assert!(
            Endpoint::new("", 443).is_err() && Endpoint::new("api.example.com", 0).is_err(),
            "Endpoint::new with an empty host or port zero must be refused"
        );
    }
}
