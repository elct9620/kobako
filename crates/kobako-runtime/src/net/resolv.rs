//! The host's own resolver, asked so a lookup can be cancelled: each platform
//! answers through the query its system hands out to be waited on and
//! dropped, so no lookup holds a thread that outlives it, as glibc's
//! `getaddrinfo` would.

#[cfg(target_os = "macos")]
mod darwin;
#[cfg(all(unix, not(target_os = "macos")))]
mod stub;
#[cfg(windows)]
mod windows;

use std::io;
#[cfg(unix)]
use std::net::Ipv6Addr;
use std::net::{IpAddr, SocketAddr};
#[cfg(unix)]
use std::sync::{Mutex, PoisonError};
#[cfg(unix)]
use std::task::{Context, Poll, Waker};

use super::HostInet;
use super::lookup::{Resolver, Resolving};
#[cfg(unix)]
use crate::reactor::Ready;

impl Resolver for HostInet {
    /// The host's resolver, asked for `name` with its trailing dot, so no
    /// search domain lengthens it.
    fn resolve(&self, name: &str) -> Resolving {
        resolve(&format!("{name}."))
    }
}

/// The host's addresses for `name`, a fully qualified name with its root.
/// Windows sorts its own answer; on a Unix host they are sorted here, as
/// glibc's `getaddrinfo` sorts what its NSS services answer.
pub(super) fn resolve(name: &str) -> Resolving {
    #[cfg(windows)]
    return windows::resolve(name);
    #[cfg(unix)]
    {
        #[cfg(target_os = "macos")]
        let resolution = darwin::resolve(name);
        #[cfg(not(target_os = "macos"))]
        let resolution = stub::resolve(name);
        let local = interface_addrs().unwrap_or_default();
        Box::pin(async move {
            let mut addresses = resolution.await?;
            sort_destinations(&mut addresses, &local);
            Ok(addresses)
        })
    }
}

/// The host's own addresses, as glibc's `__check_pf` reads them for
/// `getaddrinfo` to sort by.
pub(super) fn interface_addrs() -> io::Result<Vec<IpAddr>> {
    if_addrs::get_if_addrs().map(|interfaces| interfaces.into_iter().map(|i| i.ip()).collect())
}

/// The unspecified address of `peer`'s family at an ephemeral port, where a
/// datagram socket bound to reach `peer` sits.
pub(super) fn any_address_of(peer: SocketAddr) -> SocketAddr {
    match peer {
        SocketAddr::V4(_) => (std::net::Ipv4Addr::UNSPECIFIED, 0).into(),
        SocketAddr::V6(_) => (std::net::Ipv6Addr::UNSPECIFIED, 0).into(),
    }
}

/// `addresses` in the order glibc's `getaddrinfo` ranks destinations by its
/// first rules, stable otherwise: one no address of the host's `local` can
/// reach comes last (Rule 1), then IPv6 before IPv4, as glibc's default
/// precedence table, after RFC 3484, ranks every IPv6 prefix above IPv4
/// (Rule 6).
#[cfg(unix)]
fn sort_destinations(addresses: &mut [IpAddr], local: &[IpAddr]) {
    addresses.sort_by_key(|dest| (!is_reachable(dest, local), dest.is_ipv4()));
}

/// Whether the host holds an address `dest` can be reached from: an IPv4
/// one for IPv4, `::1` for `::1`, and a global IPv6 one for any other IPv6.
#[cfg(unix)]
fn is_reachable(dest: &IpAddr, local: &[IpAddr]) -> bool {
    match dest {
        IpAddr::V4(_) => local.iter().any(IpAddr::is_ipv4),
        IpAddr::V6(dest) if dest.is_loopback() => local.contains(&IpAddr::V6(Ipv6Addr::LOCALHOST)),
        IpAddr::V6(_) => local.iter().any(|ip| match ip {
            IpAddr::V6(ip) => !ip.is_loopback() && !ip.is_unicast_link_local(),
            IpAddr::V4(_) => false,
        }),
    }
}

/// Wakes the task waiting on a resolver's socket, keeping a change that came
/// while no task waited, so a task that reads after it learns of it.
#[cfg(unix)]
#[derive(Default)]
struct ReadyWaker(Mutex<WakerState>);

#[cfg(unix)]
#[derive(Default)]
struct WakerState {
    changed: bool,
    /// The reactor watching the socket stopped, so no change comes again.
    aborted: bool,
    waker: Option<Waker>,
}

#[cfg(unix)]
impl ReadyWaker {
    /// Ready once the socket changed since the last ready answer, and
    /// `ECONNABORTED` for good once the reactor watching it stopped;
    /// otherwise the task waits for the next change.
    fn poll_changed(&self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let mut state = self.state();
        if state.aborted {
            return Poll::Ready(Err(io::ErrorKind::ConnectionAborted.into()));
        }
        if std::mem::take(&mut state.changed) {
            return Poll::Ready(Ok(()));
        }
        state.waker = Some(cx.waker().clone());
        Poll::Pending
    }

    fn state(&self) -> std::sync::MutexGuard<'_, WakerState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wake(&self, mark: impl FnOnce(&mut WakerState)) {
        let mut state = self.state();
        mark(&mut state);
        if let Some(waker) = state.waker.take() {
            waker.wake();
        }
    }
}

#[cfg(unix)]
impl Ready for ReadyWaker {
    fn on_event(&self, _events: crate::vfs::PollMask) {
        self.wake(|state| state.changed = true);
    }

    fn abort(&self) {
        self.wake(|state| state.aborted = true);
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::net::IpAddr;
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake};
    use std::thread::{self, Thread};
    use std::time::{Duration, Instant};

    use super::resolve;
    use crate::net::lookup::LookupError;

    /// Wakes the thread that polls.
    struct Unparks(Thread);

    impl Wake for Unparks {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    /// What `future` ends with, or `None` once ten seconds pass first.
    pub(super) fn wait_for<F: Future>(future: F) -> Option<F::Output> {
        let mut future = std::pin::pin!(future);
        let waker = Arc::new(Unparks(thread::current())).into();
        let mut cx = Context::from_waker(&waker);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Poll::Ready(output) = future.as_mut().poll(&mut cx) {
                return Some(output);
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            thread::park_timeout(left.min(Duration::from_millis(50)));
        }
    }

    /// `name`'s answer, or `None` once ten seconds pass unanswered.
    fn answer_of(name: &str) -> Option<Result<Vec<IpAddr>, LookupError>> {
        wait_for(resolve(name))
    }

    #[cfg(unix)]
    #[test]
    fn an_unreachable_destination_sorts_after_a_reachable_one() {
        let v4_only: Vec<IpAddr> = vec!["127.0.0.1".parse().unwrap(), "10.0.0.2".parse().unwrap()];
        let dual: Vec<IpAddr> = vec![
            "127.0.0.1".parse().unwrap(),
            "::1".parse().unwrap(),
            "2001:db8::2".parse().unwrap(),
        ];
        let sorted = |local: &[IpAddr]| {
            let mut addresses: Vec<IpAddr> =
                vec!["192.0.2.1".parse().unwrap(), "2001:db8::1".parse().unwrap()];
            super::sort_destinations(&mut addresses, local);
            addresses
        };
        assert_eq!(
            (sorted(&v4_only), sorted(&dual)),
            (
                vec!["192.0.2.1".parse().unwrap(), "2001:db8::1".parse().unwrap()],
                vec!["2001:db8::1".parse().unwrap(), "192.0.2.1".parse().unwrap()]
            ),
            "a host with no global IPv6 address must sort IPv4 first, as RFC 6724's Rule 1 \
             puts an unusable destination last, and one with it must sort IPv6 first"
        );
    }

    #[test]
    fn localhost_resolves_to_a_loopback_address() {
        let answer = answer_of("localhost.").map(|result| result.ok());
        let is_loopback_only = |addresses: &Vec<IpAddr>| {
            !addresses.is_empty() && addresses.iter().all(IpAddr::is_loopback)
        };
        assert!(
            matches!(&answer, Some(Some(addresses)) if is_loopback_only(addresses)),
            "the host's resolver must answer localhost with loopback addresses only, got {answer:?}"
        );
    }

    #[test]
    fn a_name_under_invalid_answers_no_address() {
        let answer = answer_of("kobako.invalid.");
        assert!(
            matches!(&answer, Some(Ok(addresses)) if addresses.is_empty())
                || matches!(answer, Some(Err(_))),
            "the host's resolver must answer a name under .invalid with no address, and answer \
             at all, got {answer:?}"
        );
    }

    // @behavior NW-228
    #[test]
    fn a_name_no_query_can_carry_answers_no_name() {
        let long_label = format!("{}.test.", "a".repeat(64));
        assert_eq!(
            answer_of(&long_label),
            Some(Err(LookupError::NoName)),
            "the host's resolver must answer a name with a label past 63 bytes, which no query \
             can carry, name-unresolvable"
        );
    }

    #[test]
    fn a_query_dropped_before_its_answer_is_cancelled_cleanly() {
        drop(resolve("kobako-dropped.invalid."));
        assert!(
            answer_of("localhost.").is_some(),
            "the host's resolver must keep answering after a query was dropped unanswered"
        );
    }
}
