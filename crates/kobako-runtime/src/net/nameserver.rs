//! The nameserver a guest's lookups ask, as the `nameserver` in
//! `resolv.conf` is the one a process's `getaddrinfo` asks. The guest sends
//! no DNS packet: its lookup reaches this server through WASI, which judges
//! the name by each entry's `resolve` policy, answers a name it knows again,
//! and hands out virtual addresses in place of the real ones, as a fake-IP
//! DNS server does. The Resolver is where it asks upstream. It runs in the
//! Invocation's namespace and writes what it handed out into the table the
//! socket layer's `connect4` reads.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use super::connections::{ConnectionBudget, OpenConnections};
use super::lookup::{LookupError, NameLookup, Resolver, NS_MAXCDNAME};
use super::socket::{LOCAL_ADDRESS, VIRTUAL_BASE};
use super::Namespace;
use crate::network::{Host, Name, Network};
use crate::policy::Policy;

/// How many virtual addresses lookups may take: those below the guest's own,
/// `LOCAL_ADDRESS`, which leaves out it and the broadcast one above it.
pub(crate) const MAX_NAMED_ADDRESSES: u32 = LOCAL_ADDRESS.to_bits() - VIRTUAL_BASE;

/// The namespace whose table it writes, the Resolver it asks upstream, and
/// the entries' `resolve` policies, which judge each name.
pub struct Nameserver {
    net: Arc<Namespace>,
    resolver: Arc<dyn Resolver>,
    policies: Vec<Arc<dyn for<'a> Policy<Name<'a>>>>,
}

impl Nameserver {
    /// The nameserver every entry of `networks` makes in `net`, asking
    /// `resolver` upstream.
    pub fn new<'a>(
        networks: impl IntoIterator<Item = &'a Network>,
        net: Arc<Namespace>,
        resolver: Arc<dyn Resolver>,
    ) -> Self {
        let policies = networks
            .into_iter()
            .filter_map(|network| network.policies().resolve)
            .collect();
        Self {
            net,
            resolver,
            policies,
        }
    }

    /// A lookup of `name`. The name is read as a URL host: one spelling an
    /// address answers that address, with no query, as WIT returns an address
    /// string; an IPv4-mapped one answers its IPv4 address, as WIT never
    /// returns a mapped one. Each entry's `resolve` policy and the endpoints
    /// judge any other, as BIND's response policy zone judges a query before
    /// it recurses; a refused or unmatched name answers as NXDOMAIN before any
    /// query, as a real one would. A name no DNS query can carry answers
    /// NXDOMAIN too, the lookup keeping none of it, as glibc's `res_hnok`
    /// refuses it whatever the Resolver. A name the Invocation already
    /// translated answers its first real addresses again, with no query, so a
    /// resolver cannot rebind it. Only a query holds one of
    /// `open_connections`' places and spends one of `budget`.
    pub fn resolve(
        &self,
        name: &str,
        open_connections: &Arc<OpenConnections>,
        budget: &ConnectionBudget,
    ) -> Result<Arc<NameLookup>, LookupError> {
        let name = match Host::parse(name).ok_or(LookupError::InvalidName)? {
            Host::Address(ip) => return Ok(NameLookup::from_address(ip.to_canonical())),
            Host::Name(name) => name,
        };
        if name.len() + 2 > NS_MAXCDNAME {
            return Ok(NameLookup::with_answer(
                String::new(),
                Err(LookupError::NoName),
            ));
        }
        if !self.allows(&name) || !self.net.ruleset().admits_name(&name) {
            return Ok(NameLookup::with_answer(name, Err(LookupError::NoName)));
        }
        let addresses = self.net.real_addresses_of(&name);
        match addresses.is_empty() {
            false => Ok(NameLookup::with_answer(name, Ok(addresses))),
            true => NameLookup::start(self.resolver.clone(), name, open_connections, budget),
        }
    }

    /// Whether every `resolve` policy lets `name`, normalized, be looked up.
    pub(crate) fn allows(&self, name: &str) -> bool {
        let request = Name::new(name);
        self.policies.iter().all(|policy| policy.allows(&request))
    }

    /// Allocate the virtual addresses `lookup`'s answer is handed out at, one
    /// for each real address in the order it answered, from the bottom of the
    /// range and never reused; a name already handed them keeps them, as a
    /// fake-IP pool answers a known host; a lookup of an address keeps it as
    /// itself. `None` while the lookup is under way, its failure once it
    /// failed, and `Again` once the range cannot hold them all. The table
    /// keeps the entries until the Invocation ends.
    pub fn alloc_virtual_addresses(
        &self,
        lookup: &NameLookup,
    ) -> Option<Result<Vec<IpAddr>, LookupError>> {
        let real = match lookup.answer()? {
            Ok(real) if lookup.is_of_address() => return Some(Ok(real)),
            Ok(real) => real,
            Err(err) => return Some(Err(err)),
        };
        let to_virtual = |offset: u32| IpAddr::V4(Ipv4Addr::from(VIRTUAL_BASE + offset));
        let mut translations = self.net.translations();
        let addresses = translations
            .entries_by_name(lookup.name())
            .map(|(offset, _)| to_virtual(offset))
            .collect::<Vec<_>>();
        if !addresses.is_empty() {
            return Some(Ok(addresses));
        }
        let first = translations.entries.len();
        let Some(end) = u32::try_from(first + real.len())
            .ok()
            .filter(|end| *end <= MAX_NAMED_ADDRESSES)
        else {
            return Some(Err(LookupError::Again));
        };
        translations
            .entries
            .extend(real.into_iter().map(|ip| (lookup.name().to_string(), ip)));
        let first = u32::try_from(first).expect("below the end of the range");
        Some(Ok((first..end).map(to_virtual).collect()))
    }

    /// The namespace this nameserver runs in.
    pub(crate) fn net(&self) -> &Arc<Namespace> {
        &self.net
    }

    /// The Resolver it asks upstream.
    pub(crate) fn resolver(&self) -> &Arc<dyn Resolver> {
        &self.resolver
    }
}
