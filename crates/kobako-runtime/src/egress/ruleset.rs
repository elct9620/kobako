//! What the guest may reach, compiled for one Invocation from every entry's
//! endpoints, as an nftables ruleset with a default policy of drop. The fixed
//! sets, `metadata` and `reserved`, are kobako's own and sit in no entry, so no
//! setting reaches them.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

use super::{
    Action, Addresses, DenyReason, Endpoint, EntryError, HttpRule, Protocol, Scheme,
    ensure_nonzero_port,
};
use crate::Errno;

/// Where an address falls, by IANA's special-purpose registries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressSet {
    /// Globally reachable unicast.
    Public,
    /// RFC 1918, shared address space, and unique local addresses.
    Private,
    /// Loopback and this host's network.
    Local,
    /// Link-local addresses and the cloud metadata endpoints, never reached.
    Metadata,
    /// Multicast, broadcast, documentation, transition, and the virtual
    /// range, never reached.
    Reserved,
}

/// The cloud metadata endpoints beyond link-local, never reached.
const METADATA_V4: [Ipv4Addr; 2] = [
    Ipv4Addr::new(100, 100, 100, 200),
    Ipv4Addr::new(168, 63, 129, 16),
];

const METADATA_V6: [Ipv6Addr; 3] = [
    Ipv6Addr::new(0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254),
    Ipv6Addr::new(0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x23),
    Ipv6Addr::new(0xfd20, 0xce, 0, 0, 0, 0, 0, 0x254),
];

fn is_within(ip: Ipv4Addr, net: [u8; 4], prefix: u32) -> bool {
    let mask = u32::MAX.checked_shl(32 - prefix).unwrap_or(0);
    u32::from(ip) & mask == u32::from(Ipv4Addr::from(net)) & mask
}

fn is_within_v6(ip: Ipv6Addr, net: Ipv6Addr, prefix: u32) -> bool {
    let mask = u128::MAX.checked_shl(128 - prefix).unwrap_or(0);
    u128::from(ip) & mask == u128::from(net) & mask
}

/// The IPv4 address an IPv6 one carries, as a mapped, compatible, or NAT64
/// address does, so each is judged as the IPv4 inside. NAT64 takes both the
/// well-known prefix and the local-use one at its /96, as RFC 8215 lets a
/// DNS64 synthesize either.
fn to_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return Some(v4);
    }
    let nat64 = Ipv6Addr::new(0x64, 0xff9b, 0, 0, 0, 0, 0, 0);
    let local_nat64 = Ipv6Addr::new(0x64, 0xff9b, 1, 0, 0, 0, 0, 0);
    let compatible = Ipv6Addr::UNSPECIFIED;
    let ipv4 = Ipv4Addr::from((u128::from(ip) & 0xffff_ffff) as u32);
    (is_within_v6(ip, nat64, 96)
        || is_within_v6(ip, local_nat64, 96)
        || (is_within_v6(ip, compatible, 96) && u32::from(ipv4) > 1))
        .then_some(ipv4)
}

/// The set `ip` falls in, judging an IPv6 address carrying an IPv4 one as
/// that IPv4 address.
pub fn address_set_of(ip: IpAddr) -> AddressSet {
    match ip {
        IpAddr::V4(ip) => v4_set_of(ip),
        IpAddr::V6(ip) => match to_v4(ip) {
            Some(v4) => v4_set_of(v4),
            None => v6_set_of(ip),
        },
    }
}

fn v4_set_of(ip: Ipv4Addr) -> AddressSet {
    let globally_reachable = [
        ([192, 0, 0, 9], 32),
        ([192, 0, 0, 10], 32),
        ([192, 31, 196, 0], 24),
        ([192, 52, 193, 0], 24),
        ([192, 175, 48, 0], 24),
    ];
    if METADATA_V4.contains(&ip) || is_within(ip, [169, 254, 0, 0], 16) {
        AddressSet::Metadata
    } else if is_within(ip, [127, 0, 0, 0], 8) || is_within(ip, [0, 0, 0, 0], 8) {
        AddressSet::Local
    } else if is_within(ip, [10, 0, 0, 0], 8)
        || is_within(ip, [172, 16, 0, 0], 12)
        || is_within(ip, [192, 168, 0, 0], 16)
        || is_within(ip, [100, 64, 0, 0], 10)
    {
        AddressSet::Private
    } else if globally_reachable
        .iter()
        .any(|(net, prefix)| is_within(ip, *net, *prefix))
    {
        AddressSet::Public
    } else if is_within(ip, [192, 0, 0, 0], 24)
        || is_within(ip, [192, 0, 2, 0], 24)
        || is_within(ip, [192, 88, 99, 0], 24)
        || is_within(ip, [198, 18, 0, 0], 15)
        || is_within(ip, [198, 51, 100, 0], 24)
        || is_within(ip, [203, 0, 113, 0], 24)
        || is_within(ip, [224, 0, 0, 0], 4)
        || is_within(ip, [240, 0, 0, 0], 4)
    {
        AddressSet::Reserved
    } else {
        AddressSet::Public
    }
}

/// An IPv6 address's set. Only global unicast, `2000::/3`, is routed, so any
/// other address is reserved; within it, each block IANA's registry says no
/// route reaches is reserved, save the ones inside `2001::/23` it marks
/// globally reachable.
fn v6_set_of(ip: Ipv6Addr) -> AddressSet {
    let net = |a: u16, b: u16, c: u16| Ipv6Addr::new(a, b, c, 0, 0, 0, 0, 0);
    let globally_reachable = [
        (Ipv6Addr::new(0x2001, 1, 0, 0, 0, 0, 0, 1), 128),
        (Ipv6Addr::new(0x2001, 1, 0, 0, 0, 0, 0, 2), 128),
        (Ipv6Addr::new(0x2001, 1, 0, 0, 0, 0, 0, 3), 128),
        (net(0x2001, 3, 0), 32),
        (net(0x2001, 4, 0x112), 48),
        (net(0x2001, 0x20, 0), 28),
        (net(0x2001, 0x30, 0), 28),
    ];
    if METADATA_V6.contains(&ip) || is_within_v6(ip, net(0xfe80, 0, 0), 10) {
        AddressSet::Metadata
    } else if ip == Ipv6Addr::LOCALHOST || ip == Ipv6Addr::UNSPECIFIED {
        AddressSet::Local
    } else if is_within_v6(ip, net(0xfc00, 0, 0), 7) {
        AddressSet::Private
    } else if !is_within_v6(ip, net(0x2000, 0, 0), 3)
        || is_within_v6(ip, net(0x2001, 0xdb8, 0), 32)
        || is_within_v6(ip, net(0x2002, 0, 0), 16)
        || is_within_v6(ip, net(0x3fff, 0, 0), 20)
        || (is_within_v6(ip, net(0x2001, 0, 0), 23)
            && !globally_reachable
                .iter()
                .any(|(block, prefix)| is_within_v6(ip, *block, *prefix)))
    {
        AddressSet::Reserved
    } else {
        AddressSet::Public
    }
}

/// A host the guest names, as wasmtime-wasi's lookup reads one with the URL
/// host parser, so the hooks, the endpoints, and the resolver judge one
/// spelling of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Host {
    /// An address, from any IPv4 spelling the parser reads or a bare IPv6 one.
    Address(IpAddr),
    /// A name as its A-label: lowercase, with no trailing dot for the root.
    Name(String),
}

impl Host {
    /// `host` as the URL host parser reads it; `None` for one it refuses, as
    /// for a code point no host holds, and for a name left ending in an empty
    /// label once the root's one dot is dropped.
    pub(crate) fn parse(host: &str) -> Option<Self> {
        match url::Host::parse(host) {
            Ok(url::Host::Ipv4(ip)) => Some(Self::Address(ip.into())),
            Ok(url::Host::Ipv6(ip)) => Some(Self::Address(ip.into())),
            Ok(url::Host::Domain(name)) => {
                let name = name.strip_suffix('.').unwrap_or(&name);
                (!name.is_empty() && !name.ends_with('.')).then(|| Self::Name(name.to_string()))
            }
            // The parser reads an IPv6 address only in brackets.
            Err(_) => host
                .parse::<Ipv6Addr>()
                .ok()
                .map(|ip| Self::Address(ip.into())),
        }
    }
}

impl fmt::Display for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address(ip) => ip.fmt(f),
            Self::Name(name) => f.write_str(name),
        }
    }
}

/// What an endpoint's host matches.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pattern {
    /// An exact name.
    Name(String),
    /// Every name ending in this suffix on a label boundary, as `*.` gives it.
    Wildcard(String),
    /// Every name, as `*` alone gives it. A literal address is no name.
    AnyName,
    /// An address or a prefix, reaching what it names.
    Cidr(IpAddr, u8),
}

impl Pattern {
    /// Whether the guest picks the name this matches.
    fn is_wildcard(&self) -> bool {
        matches!(self, Self::Wildcard(_) | Self::AnyName)
    }
}

/// Why `address/prefix` text names no CIDR.
pub(crate) enum CidrFault {
    NoAddress,
    OutOfRange,
}

/// The address and prefix `address/prefix` spells, the prefix within its
/// address's width; `None` for text holding no `/`.
pub(crate) fn parse_cidr(text: &str) -> Option<Result<(IpAddr, u8), CidrFault>> {
    let (ip, prefix) = text.split_once('/')?;
    let Ok(ip) = ip.parse::<IpAddr>() else {
        return Some(Err(CidrFault::NoAddress));
    };
    Some(
        prefix
            .parse::<u8>()
            .ok()
            .filter(|p| *p <= full_prefix_of(ip))
            .map(|prefix| (ip, prefix))
            .ok_or(CidrFault::OutOfRange),
    )
}

fn parse_host(host: &str) -> Result<Pattern, EntryError> {
    if let Some(cidr) = parse_cidr(host) {
        return match cidr {
            Ok((ip, prefix)) => {
                let (ip, prefix) = to_screened_net(ip, prefix, host)?;
                Ok(Pattern::Cidr(ip, prefix))
            }
            Err(CidrFault::NoAddress) => Err(EntryError(format!(
                "an endpoint's prefix is no address: {host}"
            ))),
            Err(CidrFault::OutOfRange) => Err(EntryError(format!(
                "an endpoint's prefix is out of range: {host}"
            ))),
        };
    }
    // A host is read as the guest's is, so an address in any spelling, and
    // an IDN as its A-label, matches what the guest names.
    let no_host = || EntryError(format!("an endpoint's host is no address or name: {host}"));
    if host == "*" {
        return Ok(Pattern::AnyName);
    }
    let (name, pattern_of): (_, fn(String) -> Pattern) = match host.strip_prefix("*.") {
        Some(suffix) => (suffix, Pattern::Wildcard),
        None => (host, Pattern::Name),
    };
    match Host::parse(name) {
        // A `*` elsewhere would match no name the guest looks up, so a
        // denial written on it would deny nothing.
        Some(Host::Name(name)) if !name.contains('*') => Ok(pattern_of(name)),
        Some(Host::Address(ip)) if name == host => {
            let (ip, prefix) = to_screened_net(ip, full_prefix_of(ip), host)?;
            Ok(Pattern::Cidr(ip, prefix))
        }
        _ => Err(no_host()),
    }
}

/// The prefix the endpoint of `host` holds `net` at `prefix` as, by the
/// address `to_screened` judges: an IPv4-mapped one is the IPv4 prefix inside.
/// Any other written with an address carrying an IPv4 one is refused, a prefix
/// too short to hold those alone among them, as each is judged as the IPv4
/// one and none would match.
fn to_screened_net(net: IpAddr, prefix: u8, host: &str) -> Result<(IpAddr, u8), EntryError> {
    let IpAddr::V6(v6) = net else {
        return Ok((net, prefix));
    };
    let Some(v4) = to_v4(v6) else {
        return Ok((net, prefix));
    };
    let (v4, inner) = match prefix.checked_sub(96) {
        Some(inner) if v6.to_ipv4_mapped().is_some() => return Ok((v4.into(), inner)),
        Some(inner) => (v4, inner),
        None => (Ipv4Addr::UNSPECIFIED, 0),
    };
    Err(EntryError(format!(
        "an endpoint's address carries an IPv4 one and is judged as it, so write {v4}/{inner} \
         instead: {host}"
    )))
}

/// The address an endpoint judges `ip` as, the IPv4 one an IPv6 address
/// carries in its place; `None` for an address in a fixed set, which no
/// endpoint opens.
fn to_screened(ip: IpAddr) -> Option<IpAddr> {
    if matches!(
        address_set_of(ip),
        AddressSet::Metadata | AddressSet::Reserved
    ) {
        return None;
    }
    Some(match ip {
        IpAddr::V6(v6) => to_v4(v6).map_or(ip, IpAddr::V4),
        v4 => v4,
    })
}

/// The longest prefix an address of `ip`'s family takes.
fn full_prefix_of(ip: IpAddr) -> u8 {
    match ip {
        IpAddr::V4(_) => 32,
        IpAddr::V6(_) => 128,
    }
}

/// Whether `ip` is within `net` at `prefix`, an address of another family
/// never, read in `is_within`'s order.
fn is_within_net(ip: IpAddr, net: IpAddr, prefix: u8) -> bool {
    match (net, ip) {
        (IpAddr::V4(net), IpAddr::V4(ip)) => is_within(ip, net.octets(), u32::from(prefix)),
        (IpAddr::V6(net), IpAddr::V6(ip)) => is_within_v6(ip, net, u32::from(prefix)),
        _ => false,
    }
}

struct Rule {
    host: Pattern,
    port: u16,
    protocol: Protocol,
    addresses: Vec<Addresses>,
    rules: Vec<HttpRule>,
}

/// Whether `path` reads as one path to every server: a `.` or `..` segment,
/// an empty one inside the path, an encoded slash or backslash, an encoded
/// unreserved character, a backslash, or a `;` lets servers normalize or split
/// it differently (RFC 3986 § 5.2.4, § 6.2.2.2), so a rule matching one
/// spelling would pass another.
fn is_unambiguous(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    !(path
        .split('/')
        .any(|segment| segment == "." || segment == "..")
        || path.contains("//")
        || ["%2f", "%5c", "\\", ";"]
            .iter()
            .any(|sign| lower.contains(sign))
        || lower
            .split('%')
            .skip(1)
            .any(|escape| escape.get(..2).is_some_and(encodes_unreserved)))
}

/// Whether the two hex digits `hex` encode a character RFC 3986 calls
/// unreserved, which a server may decode before it matches.
fn encodes_unreserved(hex: &str) -> bool {
    u8::from_str_radix(hex, 16)
        .is_ok_and(|byte| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte))
}

impl Rule {
    /// Whether this rule speaks `protocol` at `port`.
    fn serves(&self, port: u16, protocol: Protocol) -> bool {
        self.port == port && self.protocol == protocol
    }

    /// Whether this rule's host holds `host`, a name or a literal address.
    fn holds(&self, host: &Host) -> bool {
        match host {
            Host::Address(ip) => self.holds_address(*ip),
            Host::Name(name) => self.names(name),
        }
    }

    /// Whether this rule's address host holds `ip`, a literal the guest named,
    /// judged as the address it stands for and never in the fixed sets.
    fn holds_address(&self, ip: IpAddr) -> bool {
        to_screened(ip).is_some_and(
            |ip| matches!(self.host, Pattern::Cidr(net, prefix) if is_within_net(ip, net, prefix)),
        )
    }

    /// Whether this endpoint's rules allow `method` on `path`: with none,
    /// every request; with some, one allowing it exactly on a path every
    /// server reads alike. A denial is `denies_request`'s to judge, across
    /// every endpoint holding the request.
    fn allows_request(&self, method: &str, path: &str) -> bool {
        self.rules.is_empty()
            || (is_unambiguous(path)
                && self
                    .rules
                    .iter()
                    .any(|rule| rule.action == Action::Allow && rule.matches(method, path)))
    }

    /// Whether this endpoint's rules deny `method` on `path`: one denying it
    /// in any spelling a lenient server routes the same, or any denial at all
    /// when servers may read the path apart.
    fn denies_request(&self, method: &str, path: &str) -> bool {
        let mut denials = self.rules.iter().filter(|rule| rule.action == Action::Deny);
        if is_unambiguous(path) {
            denials.any(|rule| rule.matches_leniently(method, path))
        } else {
            denials.next().is_some()
        }
    }

    /// Whether this rule's host names `name`, exactly or beneath its wildcard
    /// on a label boundary.
    fn names(&self, name: &str) -> bool {
        match &self.host {
            Pattern::Name(host) => host == name,
            Pattern::Wildcard(suffix) => name
                .strip_suffix(suffix.as_str())
                .is_some_and(|head| head.len() > 1 && head.ends_with('.')),
            Pattern::AnyName => true,
            Pattern::Cidr(..) => false,
        }
    }

    /// Whether `ip`, a real address the endpoint's host resolved to, falls
    /// where this rule's `addresses` let it lead. `local` holds the host's own
    /// addresses, which are local whatever registry classes them.
    fn leads_to(&self, ip: IpAddr, local: &[IpAddr]) -> bool {
        let own = local.contains(&ip);
        self.addresses.iter().any(|addresses| match addresses {
            Addresses::Public => !own && address_set_of(ip) == AddressSet::Public,
            Addresses::Private => !own && address_set_of(ip) == AddressSet::Private,
            Addresses::Local => own || address_set_of(ip) == AddressSet::Local,
            Addresses::Cidr(net, prefix) => is_within_net(ip, *net, *prefix),
        })
    }
}

/// Every endpoint one Invocation's entries let the guest reach. Each is shared
/// with the rulesets a request narrows this one to, which the guest asks for
/// as often as it sends one.
pub struct Ruleset {
    rules: Vec<Arc<Rule>>,
}

impl Ruleset {
    /// The ruleset of `endpoints`, refused for an endpoint whose host names no
    /// address, prefix, or name, or holds a `*` other than alone or as its
    /// first label, or whose port is zero, for a wildcard leading to `private`
    /// or `local`, where a guest-controlled name beneath it could reach, and
    /// for a rule that denies nothing, as one on a protocol with no requests.
    pub fn new(endpoints: impl IntoIterator<Item = Endpoint>) -> Result<Self, EntryError> {
        let rules = endpoints
            .into_iter()
            .map(|endpoint| {
                let host = parse_host(&endpoint.host)?;
                ensure_nonzero_port(&endpoint.host, endpoint.port)?;
                if host.is_wildcard()
                    && endpoint
                        .addresses
                        .iter()
                        .any(|a| matches!(a, Addresses::Private | Addresses::Local))
                {
                    return Err(EntryError(format!(
                        "a wildcard endpoint may lead only to public addresses or a CIDR: {}",
                        endpoint.host
                    )));
                }
                if endpoint.addresses.iter().any(|a| match a {
                    Addresses::Cidr(ip, prefix) => *prefix > full_prefix_of(*ip),
                    _ => false,
                }) {
                    return Err(EntryError(format!(
                        "an endpoint's addresses hold a prefix out of range: {}",
                        endpoint.host
                    )));
                }
                let addresses = endpoint
                    .addresses
                    .into_iter()
                    .map(|addresses| match addresses {
                        Addresses::Cidr(ip, prefix) => to_screened_net(ip, prefix, &endpoint.host)
                            .map(|(ip, prefix)| Addresses::Cidr(ip, prefix)),
                        set => Ok(set),
                    })
                    .collect::<Result<_, _>>()?;
                if endpoint.protocol != Protocol::Http && !endpoint.rules.is_empty() {
                    return Err(EntryError(format!(
                        "an endpoint's rules judge requests, so only an http one takes them: {}",
                        endpoint.host
                    )));
                }
                endpoint.rules.iter().try_for_each(HttpRule::validate)?;
                Ok(Arc::new(Rule {
                    host,
                    port: endpoint.port,
                    protocol: endpoint.protocol,
                    addresses,
                    rules: endpoint.rules,
                }))
            })
            .collect::<Result<_, EntryError>>()?;
        Ok(Self { rules })
    }

    /// Whether any endpoint's host names `name`, so a lookup of it may run.
    pub fn admits_name(&self, name: &str) -> bool {
        self.rules.iter().any(|rule| rule.names(name))
    }

    /// Whether any endpoint names `name` at `port` over `protocol`, wherever
    /// it leads.
    pub(crate) fn admits_service(&self, name: &str, port: u16, protocol: Protocol) -> bool {
        self.rules
            .iter()
            .any(|rule| rule.serves(port, protocol) && rule.names(name))
    }

    /// The endpoints that bind a credential of their entry to a request over
    /// `scheme` to `host` at `port` by `method` on `path`, so the secret
    /// leaves only for where they lead; `None` when none does. A request in
    /// clear takes none. An `http` endpoint binds one by naming that exact
    /// host, never through a wildcard or an address, and allowing the
    /// request, on a path every server reads alike.
    pub(crate) fn narrow_to_credential(
        &self,
        scheme: Scheme,
        host: &str,
        port: u16,
        method: &str,
        path: &str,
    ) -> Option<Self> {
        if scheme != Scheme::Https || !is_unambiguous(path) {
            return None;
        }
        self.narrow_to(|rule| {
            rule.serves(port, Protocol::Http)
                && matches!(&rule.host, Pattern::Name(name) if name == host)
                && rule.allows_request(method, path)
        })
    }

    /// The endpoints `keep` picks; `None` when it picks none.
    fn narrow_to(&self, keep: impl Fn(&Rule) -> bool) -> Option<Self> {
        let rules: Vec<_> = self
            .rules
            .iter()
            .filter(|rule| keep(rule))
            .cloned()
            .collect();
        (!rules.is_empty()).then_some(Self { rules })
    }

    /// Whether a header rewrite of these endpoints' entry is bound to a
    /// request to `host` at `port` by `method` on `path`: one an `http`
    /// endpoint of the entry holds and allows, over either scheme, since a
    /// rewrite's values are no secret.
    pub(crate) fn rewrites(&self, host: &Host, port: u16, method: &str, path: &str) -> bool {
        self.rules.iter().any(|rule| {
            rule.serves(port, Protocol::Http)
                && rule.holds(host)
                && rule.allows_request(method, path)
        })
    }

    /// The `http` endpoints allowing `method` on `path`, the path with no
    /// query, to `host` at `port`, so the request dials only where they lead,
    /// as Cilium binds a request rule to its own entry's peers; why when it
    /// is refused. A denial by any endpoint holding `host` refuses it,
    /// whatever entry gave it and wherever it leads.
    pub(crate) fn narrow_to_request(
        &self,
        host: &Host,
        port: u16,
        method: &str,
        path: &str,
    ) -> Result<Self, DenyReason> {
        let applicable_rules = self
            .narrow_to(|rule| rule.serves(port, Protocol::Http) && rule.holds(host))
            .ok_or(DenyReason::Endpoint)?;
        if applicable_rules
            .rules
            .iter()
            .any(|rule| rule.denies_request(method, path))
        {
            return Err(DenyReason::Denied);
        }
        applicable_rules
            .narrow_to(|rule| rule.allows_request(method, path))
            .ok_or(DenyReason::Rule)
    }

    /// The addresses at `port`, of `real` that the name the guest looked up
    /// resolved to, it may open a `protocol` connection to, in their order;
    /// the host's own addresses, `local`, count as local. The fixed sets
    /// refuse whatever an endpoint says; otherwise an endpoint naming the name
    /// at that port and protocol must lead to the address, so another allowed
    /// name answering the same address never borrows it.
    pub fn admitted_addresses_of(
        &self,
        name: &str,
        real: &[IpAddr],
        port: u16,
        protocol: Protocol,
        local: &[IpAddr],
    ) -> Vec<SocketAddr> {
        real.iter()
            .map(|ip| SocketAddr::new(*ip, port))
            .filter(|addr| self.admits_resolved(name, *addr, protocol, local))
            .collect()
    }

    fn admits_resolved(
        &self,
        name: &str,
        addr: SocketAddr,
        protocol: Protocol,
        local: &[IpAddr],
    ) -> bool {
        let Some(ip) = to_screened(addr.ip()) else {
            return false;
        };
        self.rules.iter().any(|rule| {
            rule.serves(addr.port(), protocol) && rule.names(name) && rule.leads_to(ip, local)
        })
    }

    /// Whether the guest may open a `protocol` connection to `addr`, the
    /// literal address it named, as nftables judges each address: refused
    /// unless an endpoint with an address host holds it, and refused in the
    /// fixed sets whatever an endpoint says. An `http` endpoint never admits
    /// raw TCP, so its rules cannot be framed around.
    pub fn admit_literal(&self, addr: SocketAddr, protocol: Protocol) -> Result<(), Errno> {
        let matched = self
            .rules
            .iter()
            .any(|rule| rule.serves(addr.port(), protocol) && rule.holds_address(addr.ip()));
        if matched {
            Ok(())
        } else {
            Err(Errno::PermissionDenied)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn admits_request(rules: &Ruleset, host: &Host, port: u16, method: &str, path: &str) -> bool {
        rules.narrow_to_request(host, port, method, path).is_ok()
    }

    // @behavior NW-012
    #[test]
    fn each_address_falls_in_its_set() {
        let set = |ip: &str| address_set_of(ip.parse().unwrap());
        assert_eq!(
            [
                set("93.184.216.34"),
                set("10.1.2.3"),
                set("100.64.0.1"),
                set("127.0.0.1"),
                set("::1"),
                set("169.254.169.254"),
                set("fd00:ec2::254"),
                set("100.100.100.200"),
                set("224.0.0.1"),
                set("198.18.0.1"),
                set("255.255.255.255"),
                set("::ffff:169.254.169.254"),
                set("64:ff9b::a9fe:a9fe"),
                set("64:ff9b:1::a9fe:a9fe"),
                set("64:ff9b:1:1::1"),
                set("2001:2::1"),
                set("2001:20::1"),
                set("3fff::1"),
                set("5f00::1"),
                set("fec0::1"),
                set("2606:4700::1111"),
            ],
            [
                AddressSet::Public,
                AddressSet::Private,
                AddressSet::Private,
                AddressSet::Local,
                AddressSet::Local,
                AddressSet::Metadata,
                AddressSet::Metadata,
                AddressSet::Metadata,
                AddressSet::Reserved,
                AddressSet::Reserved,
                AddressSet::Reserved,
                AddressSet::Metadata,
                AddressSet::Metadata,
                AddressSet::Metadata,
                AddressSet::Reserved,
                AddressSet::Reserved,
                AddressSet::Public,
                AddressSet::Reserved,
                AddressSet::Reserved,
                AddressSet::Reserved,
                AddressSet::Public,
            ],
            "each address must fall in the address set IANA's registries give it, an IPv6 address \
             carrying an IPv4 one judged as the IPv4 inside, and an IPv6 address public only \
             within 2000::/3 and outside every block the registry says no route reaches"
        );
    }

    /// The ranges of `starts` whose first or last address falls in another set
    /// than the one named, each running to the address before the next start
    /// and the last one to `end`.
    fn misplaced_ranges(starts: &[(&str, AddressSet)], end: IpAddr) -> Vec<(IpAddr, AddressSet)> {
        let starts: Vec<(IpAddr, AddressSet)> = starts
            .iter()
            .map(|(start, set)| (start.parse().unwrap(), *set))
            .collect();
        let ends = starts
            .iter()
            .skip(1)
            .map(|(start, _)| match start {
                IpAddr::V4(ip) => Ipv4Addr::from_bits(ip.to_bits() - 1).into(),
                IpAddr::V6(ip) => Ipv6Addr::from_bits(ip.to_bits() - 1).into(),
            })
            .chain([end]);
        starts
            .iter()
            .zip(ends)
            .flat_map(|((start, set), end)| [(*start, *set), (end, *set)])
            .filter(|(ip, set)| address_set_of(*ip) != *set)
            .collect()
    }

    /// Two neighbouring ranges of one set keep a row each when the code judges
    /// them apart, so the edge between them is looked up too.
    // @behavior NW-012
    #[test]
    fn each_address_set_ends_where_ianas_registries_end_it() {
        use AddressSet::{Local, Metadata, Private, Public, Reserved};
        let v4 = [
            ("0.0.0.0", Local),
            ("1.0.0.0", Public),
            ("10.0.0.0", Private),
            ("11.0.0.0", Public),
            ("100.64.0.0", Private),
            ("100.100.100.200", Metadata),
            ("100.100.100.201", Private),
            ("100.128.0.0", Public),
            ("127.0.0.0", Local),
            ("128.0.0.0", Public),
            ("168.63.129.16", Metadata),
            ("168.63.129.17", Public),
            ("169.254.0.0", Metadata),
            ("169.255.0.0", Public),
            ("172.16.0.0", Private),
            ("172.32.0.0", Public),
            ("192.0.0.0", Reserved),
            ("192.0.0.9", Public),
            ("192.0.0.11", Reserved),
            ("192.0.1.0", Public),
            ("192.0.2.0", Reserved),
            ("192.0.3.0", Public),
            ("192.88.99.0", Reserved),
            ("192.88.100.0", Public),
            ("192.168.0.0", Private),
            ("192.169.0.0", Public),
            ("198.18.0.0", Reserved),
            ("198.20.0.0", Public),
            ("198.51.100.0", Reserved),
            ("198.51.101.0", Public),
            ("203.0.113.0", Reserved),
            ("203.0.114.0", Public),
            ("224.0.0.0", Reserved),
            ("240.0.0.0", Reserved),
        ];
        let v6 = [
            ("100::", Reserved),
            ("2000::", Public),
            ("2001::", Reserved),
            ("2001:1::1", Public),
            ("2001:1::4", Reserved),
            ("2001:3::", Public),
            ("2001:4::", Reserved),
            ("2001:4:112::", Public),
            ("2001:4:113::", Reserved),
            ("2001:20::", Public),
            ("2001:30::", Public),
            ("2001:40::", Reserved),
            ("2001:200::", Public),
            ("2001:db8::", Reserved),
            ("2001:db9::", Public),
            ("2002::", Reserved),
            ("2003::", Public),
            ("3fff::", Reserved),
            ("3fff:1000::", Public),
            ("4000::", Reserved),
            ("fc00::", Private),
            ("fd00:ec2::23", Metadata),
            ("fd00:ec2::24", Private),
            ("fd00:ec2::254", Metadata),
            ("fd00:ec2::255", Private),
            ("fd20:ce::254", Metadata),
            ("fd20:ce::255", Private),
            ("fe00::", Reserved),
            ("fe80::", Metadata),
            ("fec0::", Reserved),
        ];
        assert_eq!(
            (
                misplaced_ranges(&v4, Ipv4Addr::BROADCAST.into()),
                misplaced_ranges(&v6, Ipv6Addr::from_bits(u128::MAX).into()),
            ),
            (vec![], vec![]),
            "the first and the last address of each range must fall in the address set IANA's \
             registries give it; each address listed belongs in the set beside it"
        );
    }

    fn ruleset(endpoints: &[(&str, u16, Protocol)]) -> Ruleset {
        Ruleset::new(endpoints.iter().map(|(host, port, protocol)| {
            Endpoint::new(*host, *port)
                .unwrap()
                .with_protocol(*protocol)
        }))
        .expect("each host parses")
    }

    // @behavior NW-013
    #[test]
    fn a_literal_passes_only_an_endpoint_naming_its_address() {
        let rules = ruleset(&[
            ("127.0.0.1", 4567, Protocol::Tcp),
            ("10.0.0.0/8", 6379, Protocol::Tcp),
            ("fd12::/16", 6379, Protocol::Tcp),
        ]);
        let admit =
            |addr: &str, protocol| rules.admit_literal(addr.parse().unwrap(), protocol).is_ok();
        assert_eq!(
            [
                admit("127.0.0.1:4567", Protocol::Tcp),
                admit("10.9.9.9:6379", Protocol::Tcp),
                admit("[fd12::1]:6379", Protocol::Tcp),
                admit("[fd13::1]:6379", Protocol::Tcp),
                admit("127.0.0.1:4568", Protocol::Tcp),
                admit("127.0.0.2:4567", Protocol::Tcp),
                admit("127.0.0.1:4567", Protocol::Udp),
            ],
            [true, true, true, false, false, false, false],
            "a connect to an address must pass only through an endpoint whose address host holds \
             it, at its port and protocol"
        );
    }

    // @behavior NW-014
    #[test]
    fn the_fixed_sets_refuse_whatever_an_endpoint_names() {
        let rules = ruleset(&[
            ("169.254.169.254", 80, Protocol::Tcp),
            ("224.0.0.1", 80, Protocol::Tcp),
        ]);
        assert!(
            rules
                .admit_literal("169.254.169.254:80".parse().unwrap(), Protocol::Tcp)
                .is_err()
                && rules
                    .admit_literal("224.0.0.1:80".parse().unwrap(), Protocol::Tcp)
                    .is_err(),
            "a connect to a metadata or reserved address must be refused though an endpoint \
             names it"
        );
    }

    // @behavior NW-015
    #[test]
    fn an_http_endpoint_admits_no_raw_tcp() {
        let rules = ruleset(&[("127.0.0.1", 8080, Protocol::Http)]);
        assert!(
            rules
                .admit_literal("127.0.0.1:8080".parse().unwrap(), Protocol::Tcp)
                .is_err(),
            "a raw TCP connect to an http endpoint's address must be refused"
        );
    }

    // @behavior NW-075
    #[test]
    fn an_endpoint_names_an_idn_by_its_a_label() {
        let rules = Ruleset::new([
            Endpoint::new("bücher.example", 443).unwrap(),
            Endpoint::new("*.例え.jp", 443).unwrap(),
            Endpoint::new("rooted.example.", 443).unwrap(),
        ])
        .unwrap();
        let empty_label = Ruleset::new([Endpoint::new("empty.example..", 443).unwrap()]);
        assert_eq!(
            [
                rules.admits_name("xn--bcher-kva.example"),
                rules.admits_name("www.xn--r8jz45g.jp"),
                Host::parse("Rooted.Example.").is_some_and(
                    |host| matches!(host, Host::Name(name) if rules.admits_name(&name))
                ),
                empty_label.is_err(),
                Host::parse("empty.example..").is_none(),
            ],
            [true, true, true, true, true],
            "Ruleset::admits_name must match an endpoint written as an IDN, and a wildcard over \
             one, against the A-label the guest's lookup asks for; an endpoint and a lookup must \
             drop the root's one trailing dot alike, and both refuse a name left ending in an \
             empty label"
        );
    }

    // @behavior NW-029
    #[test]
    fn a_wildcard_leading_to_private_or_local_addresses_is_refused() {
        let wildcard = |addresses| {
            Ruleset::new([Endpoint::new("*.example.com", 443)
                .unwrap()
                .with_addresses(addresses)])
            .is_ok()
        };
        assert_eq!(
            [
                wildcard(vec![Addresses::Private]),
                wildcard(vec![Addresses::Local]),
                wildcard(vec![
                    Addresses::Public,
                    Addresses::Cidr("10.0.0.0".parse().unwrap(), 8)
                ]),
            ],
            [false, false, true],
            "an invocation's ruleset must refuse a wildcard endpoint leading to private or local \
             addresses, and keep one leading to public addresses or a CIDR"
        );
    }

    // @behavior NW-315
    #[test]
    fn a_wildcard_alone_names_every_name_and_no_address() {
        let any = |addresses| {
            let endpoint = Endpoint::new("*", 443)
                .unwrap()
                .with_protocol(Protocol::Tcp);
            Ruleset::new([endpoint.with_addresses(addresses)])
        };
        let rules = any(vec![
            Addresses::Public,
            Addresses::Cidr("10.1.0.0".parse().unwrap(), 16),
        ])
        .expect("`*` leading to public addresses and a CIDR stands");
        let own: IpAddr = "93.184.216.40".parse().unwrap();
        let leads = |ip: &str| {
            let real = [ip.parse().unwrap()];
            let tcp = Protocol::Tcp;
            !rules
                .admitted_addresses_of("a.example", &real, 443, tcp, &[own])
                .is_empty()
        };
        assert_eq!(
            (
                rules.admits_name("localhost"),
                ["93.184.216.34", "10.1.2.3"].map(leads),
                ["10.2.0.1", "127.0.0.1", "93.184.216.40", "169.254.169.254"].map(leads),
                rules
                    .admit_literal("93.184.216.34:443".parse().unwrap(), Protocol::Tcp)
                    .is_ok(),
                [Addresses::Private, Addresses::Local].map(|set| any(vec![set]).is_ok()),
            ),
            (true, [true; 2], [false; 4], false, [false; 2]),
            "an endpoint of host `*` must admit a lookup of any name, a connect only where the \
             name leads to a public address or a CIDR written beside it, and no literal address, \
             and be refused over private or local addresses"
        );
    }

    // @behavior NW-316
    #[test]
    fn a_wildcard_no_name_could_match_is_refused() {
        let invalid = [
            "*.",
            "*x.com",
            "api.*.com",
            "**.example.com",
            "*.*.com",
            "127.0.0.*",
            "%2A.example.com",
            "*.127.0.0.1",
        ];
        let stands = ["*", "*.example.com", "*.com"];
        let builds = |host: &str| Ruleset::new([Endpoint::new(host, 443).unwrap()]).is_ok();
        assert_eq!(
            (invalid.map(builds), stands.map(builds)),
            ([false; 8], [true; 3]),
            "an endpoint's host must be refused with a `*` anywhere but alone or as the first \
             label of a name"
        );
    }

    // @behavior NW-317
    #[test]
    fn an_endpoint_written_as_a_mapped_address_holds_the_ipv4_one() {
        let admits = |host: &str| {
            ruleset(&[(host, 80, Protocol::Tcp)])
                .admit_literal("127.0.0.1:80".parse().unwrap(), Protocol::Tcp)
                .is_ok()
        };
        let leads = |ip: &str, prefix| {
            let endpoint = Endpoint::new("a.example", 80)
                .unwrap()
                .with_protocol(Protocol::Tcp)
                .with_addresses(vec![Addresses::Cidr(ip.parse().unwrap(), prefix)]);
            Ruleset::new([endpoint])
                .expect("the CIDR stands")
                .admitted_addresses_of(
                    "a.example",
                    &["127.0.0.1".parse().unwrap()],
                    80,
                    Protocol::Tcp,
                    &[],
                )
                .len()
        };
        let builds = |host: &str| Ruleset::new([Endpoint::new(host, 80).unwrap()]).is_ok();
        assert_eq!(
            (
                [
                    "::ffff:127.0.0.1",
                    "[::ffff:127.0.0.1]",
                    "::ffff:127.0.0.0/104",
                ]
                .map(admits),
                admits("::ffff:128.0.0.0/104"),
                leads("::ffff:127.0.0.0", 104),
                ["64:ff9b::7f00:1", "64:ff9b::/96", "::1", "2001:db8::/96"].map(builds),
                ["64:ff9b::/64", "::ffff:0:0/90", "::/0"].map(builds),
            ),
            (
                [true; 3],
                false,
                1,
                [false, false, true, true],
                [false, false, true],
            ),
            "an endpoint's host or addresses written as an IPv4-mapped address must hold the IPv4 \
             address inside, and a host carrying an IPv4 one any other way, or in a prefix \
             shorter than 96, must be refused"
        );
    }

    // @behavior NW-317
    #[test]
    fn a_refused_address_names_the_prefix_to_write_instead() {
        let refusal = |host: &str| {
            Ruleset::new([Endpoint::new(host, 80).unwrap()])
                .err()
                .map(|error| error.to_string())
                .unwrap_or_default()
        };
        assert_eq!(
            [
                ("64:ff9b::/96", "0.0.0.0/0"),
                ("64:ff9b::a00:0/104", "10.0.0.0/8"),
                ("64:ff9b::7f00:1", "127.0.0.1/32"),
                ("::ffff:10.0.0.0/90", "0.0.0.0/0"),
            ]
            .map(|(host, ipv4)| refusal(host).contains(&format!("write {ipv4} instead"))),
            [true; 4],
            "refusing an endpoint's host for the IPv4 address it carries must name the IPv4 prefix \
             reaching the same addresses"
        );
    }

    // @behavior NW-008
    #[test]
    fn an_endpoint_whose_port_turns_zero_is_refused() {
        let mut endpoint = Endpoint::new("api.example.com", 443).unwrap();
        endpoint.port = 0;
        assert!(
            Ruleset::new([endpoint]).is_err(),
            "an invocation's ruleset must refuse an endpoint whose port was set to zero after \
             Endpoint::new built it"
        );
    }

    // @behavior NW-150
    #[test]
    fn an_address_prefix_out_of_range_is_refused() {
        let leading_to = |ip: &str, prefix| {
            Ruleset::new([Endpoint::new("api.example.com", 443)
                .unwrap()
                .with_addresses(vec![Addresses::Cidr(ip.parse().unwrap(), prefix)])])
            .is_ok()
        };
        assert_eq!(
            [
                leading_to("10.0.0.0", 32),
                leading_to("10.0.0.0", 40),
                leading_to("fd00::", 128),
                leading_to("fd00::", 129),
            ],
            [true, false, true, false],
            "Ruleset::new must refuse an endpoint whose addresses hold a CIDR prefix longer than \
             its family's address, and keep one at the full length"
        );
    }

    // @behavior NW-044
    #[test]
    fn an_http_endpoints_rules_admit_only_the_methods_and_paths_they_allow() {
        let rules = Ruleset::new([
            Endpoint::new("api.example.com", 443)
                .unwrap()
                .with_rules(vec![
                    HttpRule::new(Action::Allow, Some("get"), "/repos/**"),
                    HttpRule::new(Action::Allow, None, "/status"),
                    HttpRule::new(Action::Deny, None, "/repos/*/secrets"),
                ]),
            Endpoint::new("open.example.com", 443).unwrap(),
        ])
        .unwrap();
        let admit = |host, method, path| {
            admits_request(&rules, &Host::parse(host).unwrap(), 443, method, path)
        };
        assert_eq!(
            [
                admit("api.example.com", "GET", "/repos/a/b"),
                admit("api.example.com", "POST", "/repos/a/b"),
                admit("api.example.com", "DELETE", "/status"),
                admit("api.example.com", "GET", "/repos/a/secrets"),
                admit("api.example.com", "GET", "/repos/../admin"),
                admit("api.example.com", "GET", "/repos/a%2fb"),
                admit("api.example.com", "GET", "/repos/%61"),
                admit("api.example.com", "GET", "/repos/a/./secrets"),
                admit("api.example.com", "GET", "/repos/a//secrets"),
                admit("api.example.com", "GET", "/repos/a/%73ecrets"),
                admit("api.example.com", "GET", "/repos/a/b%20c/"),
                admit("api.example.com", "GET", "/repos/a/secrets/"),
                admit("api.example.com", "GET", "/repos/a/SECRETS"),
                admit("api.example.com", "GET", "/STATUS"),
                admit("api.example.com", "GET", "/status-page"),
                admit("api.example.com", "GET", "/my-status"),
                admit("api.example.com", "GET", "/repos-old/a"),
                admit("open.example.com", "PUT", "/anything/at/all"),
            ],
            [
                true, false, true, false, false, false, false, false, false, false, true, false,
                false, false, false, false, false, true
            ],
            "http endpoints must pass only a request their rules allow and none denies, refuse a \
             path servers may split or normalize differently (a . segment, an empty one, an \
             encoded unreserved character) while passing an encoded space and a trailing slash, \
             refuse a denied path however a lenient server spells it (a trailing slash, another \
             case) while an allow matches exactly, never a segment holding more than its text, \
             and pass any request to an endpoint with no rules"
        );
    }

    // @behavior NW-044
    #[test]
    fn a_denied_path_is_refused_percent_encoded_and_written_so_too() {
        let rules =
            Ruleset::new([Endpoint::new("api.example.com", 443)
                .unwrap()
                .with_rules(vec![
                    HttpRule::new(Action::Allow, None, "/**"),
                    HttpRule::new(Action::Deny, None, "/admin:keys"),
                    HttpRule::new(Action::Deny, None, "/a%20b"),
                    HttpRule::new(Action::Deny, None, "/caf\u{e9}"),
                    HttpRule::new(Action::Deny, None, "/%2A"),
                ])])
            .unwrap();
        let admit = |path| {
            admits_request(
                &rules,
                &Host::parse("api.example.com").unwrap(),
                443,
                "GET",
                path,
            )
        };
        assert_eq!(
            [
                admit("/admin:keys"),
                admit("/admin%3Akeys"),
                admit("/ADMIN%3akeys/"),
                admit("/a%20b"),
                admit("/caf%C3%A9"),
                admit("/*"),
                admit("/admin%253Akeys"),
                admit("/status"),
            ],
            [false, false, false, false, false, false, true, true],
            "an endpoint denying a path must refuse it percent-encoded, whichever way the rule \
             writes it, take an encoded star in the rule as the character, and pass any other path"
        );
    }

    // @behavior NW-323
    #[test]
    fn a_star_in_a_path_rule_stands_for_text_within_its_segment() {
        let deny = |path| HttpRule::new(Action::Deny, None, path);
        let rules =
            Ruleset::new([Endpoint::new("api.example.com", 443)
                .unwrap()
                .with_rules(vec![
                    HttpRule::new(Action::Allow, None, "/**"),
                    deny("/admin*"),
                    deny("/files/*.key"),
                    deny("/a*b*c"),
                    deny("/keys/*"),
                ])])
            .unwrap();
        let host = Host::parse("api.example.com").unwrap();
        let admitted_paths = |paths: &[&'static str]| -> Vec<&'static str> {
            let admits = |path: &&&str| admits_request(&rules, &host, 443, "GET", path);
            paths.iter().filter(admits).copied().collect()
        };
        let denied_paths = [
            "/admin",
            "/admin2",
            "/ADMIN-old/",
            "/admin%3Akeys",
            "/files/.key",
            "/files/a.key",
            "/files/a.key.KEY",
            "/abc",
            "/a-b-b-c",
            "/keys/a/",
            "/keys/",
            "/KEYS/",
        ];
        let allowed_paths = [
            "/keys",
            "/admin/users",
            "/my-admin",
            "/files/a.key2",
            "/files/a/b.key",
            "/files/key",
            "/acb",
            "/ab",
        ];
        assert_eq!(
            (
                admitted_paths(&denied_paths),
                admitted_paths(&allowed_paths)
            ),
            (vec![], allowed_paths.to_vec()),
            "a denial on /admin*, /files/*.key, /a*b*c, and /keys/* must refuse each path whose \
             segment holds those texts in turn, an empty last one too, and no other nor any a \
             segment deeper"
        );
    }

    // @behavior NW-323
    #[test]
    fn an_allow_of_a_star_within_a_segment_matches_the_path_as_sent() {
        let rules = Ruleset::new([Endpoint::new("api.example.com", 443)
            .unwrap()
            .with_rules(vec![HttpRule::new(Action::Allow, None, "/v*/items")])])
        .unwrap();
        let host = Host::parse("api.example.com").unwrap();
        assert_eq!(
            ["/v1/items", "/v/items", "/V1/items", "/v1/x/items"]
                .map(|path| admits_request(&rules, &host, 443, "GET", path)),
            [true, true, false, false],
            "an allow of /v*/items must pass any version of that path in its own case, and no \
             path a segment deeper"
        );
    }

    // @behavior NW-313
    #[test]
    fn a_rule_no_request_could_match_is_refused() {
        let compiles = |method, path: &str| {
            Ruleset::new([Endpoint::new("api.example.com", 443)
                .unwrap()
                .with_rules(vec![HttpRule::new(Action::Deny, method, path)])])
            .is_ok()
        };
        assert_eq!(
            [
                compiles(None, "admin"),
                compiles(None, ""),
                compiles(Some("GET "), "/admin"),
                compiles(Some(""), "/admin"),
                compiles(Some("*"), "/admin"),
                compiles(None, "/admin?all=1"),
                compiles(None, "/admin#top"),
                compiles(None, "*admin"),
                compiles(None, "*"),
                compiles(None, "*/admin"),
                compiles(None, "/admin**"),
                compiles(None, "/***"),
            ],
            [false; 12],
            "an endpoint's rule whose method is * or no HTTP token, or whose path starts with \
             neither / nor a ** segment, holds a query or a fragment, or a ** amid a segment, \
             must be refused"
        );
        assert_eq!(
            [
                compiles(None, "/admin"),
                compiles(None, "**"),
                compiles(None, "/a/*/b/**"),
                compiles(None, "/a%2Ab"),
                compiles(Some("get"), "/admin"),
            ],
            [true; 5],
            "an endpoint's rule whose stars are whole segments, or written %2A, must be kept"
        );
    }

    // @behavior NW-320
    #[test]
    fn rules_on_a_protocol_with_no_requests_are_refused() {
        let compiles = |protocol, rules| {
            Ruleset::new([Endpoint::new("api.example.com", 443)
                .unwrap()
                .with_protocol(protocol)
                .with_rules(rules)])
            .is_ok()
        };
        let deny = || vec![HttpRule::new(Action::Deny, None, "/admin")];
        assert_eq!(
            [
                compiles(Protocol::Tcp, deny()),
                compiles(Protocol::Udp, deny()),
                compiles(Protocol::Tcp, Vec::new()),
                compiles(Protocol::Http, deny()),
            ],
            [false, false, true, true],
            "a tcp or udp endpoint given rules must be refused, as it judges no request by them"
        );
    }

    // @behavior NW-050
    #[test]
    fn a_credential_binds_only_an_https_request_its_endpoint_allows() {
        let rules = Ruleset::new([Endpoint::new("api.example.com", 443)
            .unwrap()
            .with_rules(vec![HttpRule::new(Action::Allow, Some("get"), "/repos/**")])])
        .unwrap();
        let binds = |scheme, method, path| {
            rules
                .narrow_to_credential(scheme, "api.example.com", 443, method, path)
                .is_some()
        };
        assert_eq!(
            [
                binds(Scheme::Https, "GET", "/repos/a"),
                binds(Scheme::Http, "GET", "/repos/a"),
                binds(Scheme::Https, "POST", "/repos/a"),
            ],
            [true, false, false],
            "a credential must bind to an https request its exact-host endpoint allows, and never \
             to the same request in clear or by a method the rules refuse"
        );
    }

    // @behavior NW-272
    #[test]
    fn a_denial_in_one_entry_refuses_what_another_entry_allows() {
        let rules = Ruleset::new([
            Endpoint::new("api.example.com", 443)
                .unwrap()
                .with_rules(vec![
                    HttpRule::new(Action::Allow, None, "/**"),
                    HttpRule::new(Action::Deny, None, "/admin"),
                ]),
            Endpoint::new("api.example.com", 443).unwrap(),
        ])
        .unwrap();
        let admit = |path| {
            admits_request(
                &rules,
                &Host::parse("api.example.com").unwrap(),
                443,
                "GET",
                path,
            )
        };
        assert_eq!(
            [admit("/admin"), admit("/%61dmin"), admit("/status")],
            [false, false, true],
            "an endpoint denying /admin must refuse it, and a path servers may read apart, even \
             where another entry's endpoint at that host and port has no rules, and still pass \
             any other path"
        );
    }
}
