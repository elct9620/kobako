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

use super::Namespace;
use super::connections::{ConnectionBudget, OpenConnections};
use super::lookup::{LookupError, NameLookup, Resolver, fits_query};
use super::socket::{LOCAL_ADDRESS, VIRTUAL_BASE};
use super::trace::trace_deny_access;
use crate::egress::{DenyReason, Host, Name};
use crate::policy::Policy;

/// How many virtual addresses lookups may take: those below the guest's own,
/// `LOCAL_ADDRESS`, which leaves out it and the broadcast one above it.
const MAX_NAMED_ADDRESSES: u32 = LOCAL_ADDRESS.to_bits() - VIRTUAL_BASE;

/// One entry's `resolve` policy.
pub(crate) type ResolvePolicy = Arc<dyn for<'a> Policy<Name<'a>>>;

/// Whether every one of `policies` lets `name`, normalized, be looked up.
pub(crate) fn resolve_allows(policies: &[ResolvePolicy], name: &str) -> bool {
    let request = Name::new(name);
    policies.iter().all(|policy| policy.allows(&request))
}

/// The namespace whose table it writes, the Resolver it asks upstream, and
/// the entries' `resolve` policies, which judge each name.
pub struct Nameserver {
    net: Arc<Namespace>,
    resolver: Arc<dyn Resolver>,
    policies: Vec<ResolvePolicy>,
}

impl Nameserver {
    /// The nameserver running in `net`, judging each name by `policies` and
    /// asking `resolver` upstream.
    pub(crate) fn new(
        net: Arc<Namespace>,
        resolver: Arc<dyn Resolver>,
        policies: Vec<ResolvePolicy>,
    ) -> Self {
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
    /// resolver cannot rebind it. Only a query is charged to
    /// `open_connections` and spends one of `budget`.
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
        if !fits_query(&name) {
            return Ok(NameLookup::with_answer(
                String::new(),
                Err(LookupError::NoName),
            ));
        }
        let reason = if !resolve_allows(&self.policies, &name) {
            Some(DenyReason::Policy)
        } else if !self.net.ruleset().admits_name(&name) {
            Some(DenyReason::Endpoint)
        } else {
            None
        };
        if let Some(reason) = reason {
            trace_deny_access(reason, &name, None);
            return Ok(NameLookup::with_answer(name, Err(LookupError::NoName)));
        }
        let addresses = self.net.real_addresses_of(&name);
        if addresses.is_empty() {
            NameLookup::start(&*self.resolver, name, open_connections, budget)
        } else {
            Ok(NameLookup::with_answer(name, Ok(addresses)))
        }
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
            Ok(real) if lookup.is_literal() => return Some(Ok(real)),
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
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::super::stack::testing::CountsDials;
    use super::super::testing::{
        Invocation, ResolvesNames, dial, resolve_virtual_addresses, resolving_network, settle, tcp,
        wait_for_answer,
    };
    use super::super::{HostInet, HyperOutbound, Resolving};
    use super::*;
    use crate::egress::{Addresses, Builder, Egress};
    use crate::security::prepare_creds;

    #[test]
    fn a_lookup_asks_the_resolver_the_network_was_handed_apart_from_its_stack() {
        let resolver = Arc::new(ResolvesNames {
            answers: Mutex::new(vec!["10.0.0.1".parse().unwrap()]),
            ..ResolvesNames::default()
        });
        let mut entry = Builder::default();
        entry.endpoint(tcp("cache.internal", 6379));
        let egress = Egress::new("names", Arc::new(entry)).unwrap();
        let net = Invocation::new(
            &[&egress],
            Arc::new(CountsDials::default()),
            resolver.clone(),
            None,
            None,
        )
        .expect("the endpoints compile");
        let answer = wait_for_answer(&net.resolve("cache.internal").unwrap());
        assert_eq!(
            (answer, resolver.lookups.load(Ordering::SeqCst)),
            (Ok(vec!["10.0.0.1".parse().unwrap()]), 1),
            "a guest's lookup must ask the Resolver its network was made with, apart from the \
             network stack that dials, and answer what that Resolver answered"
        );
    }

    // @behavior NW-024
    #[test]
    fn a_name_no_endpoint_names_or_a_policy_refuses_answers_nxdomain_unasked() {
        let stack = Arc::new(ResolvesNames::default());
        let net = resolving_network(
            vec![tcp("cache.internal", 6379), tcp("*.example.com", 443)],
            "blocked.example.com",
            stack.clone(),
        );
        let answers = [
            "other.internal",
            "blocked.example.com",
            "example.com",
            ".example.com",
            "evilexample.com",
        ]
        .map(|name| wait_for_answer(&net.resolve(name).unwrap()));
        assert!(
            answers
                .iter()
                .all(|answer| *answer == Err(LookupError::NoName))
                && stack.lookups.load(Ordering::SeqCst) == 0,
            "a guest's lookup of a name no endpoint names, one a resolve policy refuses, or a \
             wildcard's own apex or a name only ending in its text must answer name-unresolvable \
             without asking the resolver, got {answers:?}"
        );
    }

    // @behavior NW-250
    #[test]
    fn a_name_no_dns_query_carries_answers_nxdomain_unasked() {
        let stack = Arc::new(ResolvesNames {
            answers: Mutex::new(vec!["127.0.0.1".parse().unwrap()]),
            ..ResolvesNames::default()
        });
        let net = resolving_network(vec![tcp("*.example.com", 443)], "", stack.clone());
        let name_of = |len: usize| {
            let prefix = vec!["a".repeat(60); 5].join(".");
            format!("{}.example.com", &prefix[..len - ".example.com".len()])
        };
        let answers = [254, 253].map(|len| wait_for_answer(&net.resolve(&name_of(len)).unwrap()));
        assert_eq!(
            (answers, stack.lookups.load(Ordering::SeqCst)),
            (
                [
                    Err(LookupError::NoName),
                    Ok(vec!["127.0.0.1".parse().unwrap()])
                ],
                1
            ),
            "a lookup of a 254-byte name, past the 255 bytes a DNS query carries, must answer \
             name-unresolvable without asking the resolver, while a 253-byte one is asked"
        );
    }

    /// A resolver failing each name by the kind its first label spells.
    struct FailsByKind;

    impl Resolver for FailsByKind {
        fn resolve(&self, name: &str) -> Resolving {
            let failure = match name.split('.').next() {
                Some("again") => LookupError::Again,
                Some("fail") => LookupError::Fail,
                _ => LookupError::NoName,
            };
            Box::pin(std::future::ready(Err(failure)))
        }
    }

    // @behavior NW-228
    #[test]
    fn a_lookup_answers_the_kind_of_failure_its_resolver_names() {
        let mut entry = Builder::default();
        entry.endpoint(tcp("*.example.com", 443));
        let egress = Egress::new("names", Arc::new(entry)).unwrap();
        let net = Invocation::new(
            &[&egress],
            Arc::new(ResolvesNames::default()),
            Arc::new(FailsByKind),
            None,
            None,
        )
        .expect("the endpoints compile");
        let answers = ["gone.example.com", "again.example.com", "fail.example.com"]
            .map(|name| wait_for_answer(&net.resolve(name).unwrap()));
        assert_eq!(
            answers,
            [
                Err(LookupError::NoName),
                Err(LookupError::Again),
                Err(LookupError::Fail)
            ],
            "a guest's lookup must answer name-unresolvable, temporary-resolver-failure, or \
             permanent-resolver-failure as the resolver finds no address, cannot answer now, or \
             cannot answer at all"
        );
    }

    // @behavior NW-149
    #[test]
    fn a_names_virtual_addresses_run_out_at_the_ranges_end() {
        let every = (0..MAX_NAMED_ADDRESSES)
            .map(|offset| IpAddr::V4(Ipv4Addr::from(0x0A00_0000 + offset)))
            .collect::<Vec<_>>();
        let stack = Arc::new(ResolvesNames {
            answers: Mutex::new(every),
            ..ResolvesNames::default()
        });
        let net = resolving_network(
            vec![tcp("cache.internal", 6379), tcp("db.internal", 5432)],
            "",
            stack.clone(),
        );
        let count_of = |name: &str| {
            let lookup = net.resolve(name).expect("the lookup starts");
            wait_for_answer(&lookup).expect("the name resolves");
            net.nameserver
                .alloc_virtual_addresses(&lookup)
                .expect("the lookup answered")
                .map(|addresses| addresses.len())
        };
        let first = count_of("cache.internal");
        *stack.answers.lock().unwrap() = vec!["127.0.0.1".parse().unwrap()];
        let past = count_of("db.internal");
        let again = count_of("cache.internal");
        let every = MAX_NAMED_ADDRESSES as usize;
        assert_eq!(
            (first, past, again),
            (Ok(every), Err(LookupError::Again), Ok(every)),
            "a lookup must answer temporary-failure once the names took every virtual address \
             below the local one, and a name already handed its addresses must keep them"
        );
    }

    // @behavior NW-175
    #[test]
    fn a_name_keeps_its_virtual_addresses_and_first_answer_for_the_invocation() {
        let stack = Arc::new(ResolvesNames {
            answers: Mutex::new(vec![
                "127.0.0.1".parse().unwrap(),
                "127.0.0.2".parse().unwrap(),
            ]),
            ..ResolvesNames::default()
        });
        let refusing = Arc::new(AtomicBool::new(false));
        let mut entry = Builder::default();
        entry.endpoint(tcp("cache.internal", 6379).with_addresses(vec![Addresses::Local]));
        let refuses = refusing.clone();
        entry.resolve_policy(move |_: &Name<'_>| !refuses.load(Ordering::SeqCst));
        let egress = Egress::new("names", Arc::new(entry)).unwrap();
        let net = Invocation::for_egress(
            &egress,
            stack.clone(),
            Arc::new(HyperOutbound::through(&HostInet)),
        );
        let first = resolve_virtual_addresses(&net, "cache.internal");
        *stack.answers.lock().unwrap() = vec!["10.0.0.1".parse().unwrap()];
        let again = net.resolve("Cache.Internal.").expect("the lookup starts");
        let answer = wait_for_answer(&again);
        let second = resolve_virtual_addresses(&net, "cache.internal");
        let cred = prepare_creds(&[], None);
        let sock = dial(&net, &cred, second[1]).expect("the endpoint leads there");
        settle(&sock);
        refusing.store(true, Ordering::SeqCst);
        let result = wait_for_answer(&net.resolve("cache.internal").expect("it answers"));
        assert_eq!(
            (
                first,
                second,
                answer,
                result,
                stack.lookups.load(Ordering::SeqCst),
                net.translations().entries.len(),
                stack.dials.lock().unwrap().clone()
            ),
            (
                vec![
                    "198.18.0.0:6379".parse().unwrap(),
                    "198.18.0.1:6379".parse().unwrap()
                ],
                vec![
                    "198.18.0.0:6379".parse().unwrap(),
                    "198.18.0.1:6379".parse().unwrap()
                ],
                Ok(vec![
                    "127.0.0.1".parse().unwrap(),
                    "127.0.0.2".parse().unwrap()
                ]),
                Err(LookupError::NoName),
                1,
                2,
                vec!["127.0.0.2:6379".parse().unwrap()]
            ),
            "a name looked up again in one Invocation, in any spelling of it, must answer the \
             same virtual addresses, each standing for the same first real address, query the \
             resolver once, and take no second entries, so a resolver cannot rebind it, while a \
             resolve policy that refuses it later still answers NXDOMAIN"
        );
    }
}
