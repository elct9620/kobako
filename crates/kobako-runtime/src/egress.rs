//! The egress Grant: one named entry of the outbound rules a Host App hands
//! the guest, which reaches out and never accepts a connection. Each entry
//! is one Grant, so a Context replaces it by its name, as one Mount by its
//! path.

mod builder;
mod ruleset;

use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;

pub use builder::Builder;
pub(crate) use ruleset::Host;
pub(crate) use ruleset::Ruleset;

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
    /// first time, on the thread building the Sandbox.
    pub fn new(name: impl Into<String>, entry: Arc<dyn Entry>) -> Result<Self, EntryError> {
        let name = name.into();
        if name.is_empty() {
            return Err(EntryError("an entry's name must not be empty".to_string()));
        }
        crate::net::load_platform_verifier();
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

    /// The credentials this entry swaps into requests bound to its own
    /// endpoints, as it answers for this Invocation.
    pub fn credentials(&self) -> Vec<Credential> {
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

    /// The credentials swapped into a request bound to this entry's own
    /// endpoints.
    fn credentials(&self) -> Vec<Credential> {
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

    /// The bytes, for the one header they are swapped into.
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

/// Where a credential's value goes: the `authorization` header as a bearer
/// token or a basic pair, or one named header, as OpenShell's `auth_style`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Placement {
    Bearer,
    Basic,
    /// A header by its name, matched in any case.
    Header(String),
}

impl Placement {
    /// The header the value is swapped into.
    pub fn header(&self) -> &str {
        match self {
            Placement::Bearer | Placement::Basic => "authorization",
            Placement::Header(name) => name,
        }
    }
}

/// What resolves a credential's value as a bound request leaves: the value,
/// `None` to send nothing, or `CredentialUnavailable` when it cannot say,
/// which refuses the request. Caching and refresh are its own.
pub trait CredentialSource: Send + Sync {
    fn value_of(&self, request: &Request<'_>) -> Result<Option<Secret>, CredentialUnavailable>;
}

impl<F> CredentialSource for F
where
    F: Fn(&Request<'_>) -> Result<Option<Secret>, CredentialUnavailable> + Send + Sync,
{
    fn value_of(&self, request: &Request<'_>) -> Result<Option<Secret>, CredentialUnavailable> {
        self(request)
    }
}

/// A credential's source that failed to answer, so its request leaves
/// nowhere rather than unauthenticated, as Envoy's credential injector and
/// OpenShell refuse a request whose credential they could not resolve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CredentialUnavailable;

/// A placement and a placeholder paired with the source of the value that
/// replaces the placeholder there.
#[derive(Clone)]
#[non_exhaustive]
pub struct Credential {
    pub placement: Placement,
    /// The string the Host App hands the guest in the value's place.
    pub placeholder: String,
    pub source: Arc<dyn CredentialSource>,
}

impl Credential {
    pub fn new(
        placement: Placement,
        placeholder: impl Into<String>,
        source: Arc<dyn CredentialSource>,
    ) -> Self {
        Self {
            placement,
            placeholder: placeholder.into(),
            source,
        }
    }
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

/// One HTTP request the guest sends, as the `request?` hook judges it: the
/// authority, method, scheme, and path it named, and its header names, never
/// a header's value.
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
    /// Lowercase.
    pub header_names: &'a [&'a str],
}

impl<'a> Request<'a> {
    pub fn new(
        authority: (&'a str, u16),
        method: &'a str,
        scheme: &'a str,
        path: &'a str,
        header_names: &'a [&'a str],
    ) -> Self {
        Self {
            authority,
            method,
            scheme,
            path,
            header_names,
        }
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
    /// An exact name, a label-boundary wildcard, or an address.
    pub host: String,
    pub port: u16,
    pub protocol: Protocol,
    /// Where the host's name may lead.
    pub addresses: Vec<Addresses>,
    /// For an `http` endpoint, the methods and paths it allows and denies;
    /// with none, it allows every request.
    pub rules: Vec<HttpRule>,
}

/// One rule an `http` endpoint judges a request by: a method, or any, and a
/// path pattern, where `*` stands for one segment and `**` for any number.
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

    /// Whether this rule speaks to `method` on `path`, the method in its own
    /// case, as RFC 9110 holds a method case-sensitive.
    pub(crate) fn matches(&self, method: &str, path: &str) -> bool {
        self.method.as_deref().is_none_or(|own| own == method) && glob_matches(&self.path, path)
    }

    /// Whether this rule speaks to `method` on `path` as a lenient server
    /// routes it, ignoring case and a trailing slash, so that a deny refuses
    /// every spelling such a server serves as the denied method and path.
    pub(crate) fn matches_leniently(&self, method: &str, path: &str) -> bool {
        let (pattern, path) = (self.path.to_ascii_lowercase(), path.to_ascii_lowercase());
        let untrailed = |path: &str| -> String {
            match path.strip_suffix('/') {
                Some(rest) if !rest.is_empty() => rest.to_string(),
                _ => path.to_string(),
            }
        };
        self.method
            .as_deref()
            .is_none_or(|own| own.eq_ignore_ascii_case(method))
            && glob_matches(&untrailed(&pattern), &untrailed(&path))
    }
}

/// Whether `path` fits `pattern`, segment by segment, as a path glob does:
/// `**` takes any number of segments and `*` one. It walks both once, going
/// back only to the last `**`, as wildcard matching does, so a path the
/// guest names costs at most its segments times the pattern's.
fn glob_matches(pattern: &str, path: &str) -> bool {
    let pattern = pattern.split('/').collect::<Vec<_>>();
    let path = path.split('/').collect::<Vec<_>>();
    let (mut at, mut segment) = (0, 0);
    // Where the pattern resumes past its last `**`, and the path segment
    // that `**` takes up to.
    let mut last_any: Option<(usize, usize)> = None;
    while segment < path.len() {
        match pattern.get(at) {
            Some(&"**") => {
                last_any = Some((at + 1, segment));
                at += 1;
            }
            Some(&own) if own == "*" || own == path[segment] => {
                at += 1;
                segment += 1;
            }
            _ => match last_any {
                Some((resume, taken)) => {
                    last_any = Some((resume, taken + 1));
                    at = resume;
                    segment = taken + 1;
                }
                None => return false,
            },
        }
    }
    pattern[at..].iter().all(|own| *own == "**")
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

/// Whether a request travels in clear or over TLS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Scheme {
    Http,
    Https,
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
        let started = std::time::Instant::now();
        let fits = rule.matches("GET", &path);
        assert!(
            !fits && started.elapsed() < std::time::Duration::from_secs(1),
            "a rule /**/**/**/x must refuse a 32767-segment path that ends elsewhere within a \
             second, not after {:?}",
            started.elapsed()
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
