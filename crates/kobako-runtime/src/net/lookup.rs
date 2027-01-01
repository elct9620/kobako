//! A name lookup in flight, as the guest's `getaddrinfo` waits on it: the
//! query is resolved on the thread that waits for it, woken through the
//! lookup's wait queue so the deadline ends the wait. Linux leaves resolution
//! to userspace, where a process's own query ends with it, so the Resolver is
//! a service apart from the network stack, as glibc's NSS names one, and
//! dropping a lookup cancels its query.

use std::collections::HashSet;
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};

use super::connections::{ConnectionBudget, ConnectionCharge, OpenConnections, try_charge};
use super::task::Task;
use crate::cred::Cred;
use crate::filesystem::anon_inode_getfile;
use crate::trace::{EXCEPTION, Key, Span, Value};
use crate::vfs::{FMode, File, FileOperations, OpenHow, PollMask};
use crate::wait::{PollTable, WaitQueueHead, poll_wait};

/// glibc's `NS_MAXCDNAME`: the most bytes a name takes on the wire, its
/// length bytes and root label counted.
const NS_MAXCDNAME: usize = 255;

/// Whether a DNS query can carry `name`, as `ns_name_pton` encodes one.
pub(crate) fn fits_query(name: &str) -> bool {
    name.len() + 2 <= NS_MAXCDNAME
}

/// A name's addresses still coming, which the asking thread polls as it
/// waits, as reqwest's `Resolving` is.
pub type Resolving = Pin<Box<dyn Future<Output = Result<Vec<IpAddr>, LookupError>> + Send>>;

/// What answers a name upstream, as a glibc NSS service answers
/// `getaddrinfo`, apart from the network stack that dials what it answered.
/// The nameserver and the L7 proxy both ask it.
pub trait Resolver: Send + Sync {
    /// The addresses `name`, a fully qualified name, resolves to. It is
    /// called on the thread that asks, never the reactor, so starting a query
    /// may wait briefly as a system call does. That thread polls the future
    /// too, so polling it must never block, and dropping it cancels the
    /// query, so no query outlives the lookup that asked. A failure names its
    /// kind as an NSS module reports `h_errno` to `getaddrinfo`: no address
    /// answers `NoName` or an empty list, a resolver it cannot reach now
    /// `Again`, and one that cannot answer the name at all `Fail`.
    fn resolve(&self, name: &str) -> Resolving;
}

/// Why a lookup has no address, as `getaddrinfo` names each by its `EAI_`
/// code; a Wasm Driver turns each into its ABI's code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LookupError {
    /// No URL host spells the name, so it is no domain name or address at
    /// all.
    InvalidName,
    /// `EAI_NONAME`: the name resolves to nothing, or no entry lets the guest
    /// look it up; the two answer alike, so a refusal reads as NXDOMAIN.
    NoName,
    /// `EAI_FAIL`: the resolver cannot answer this name at all.
    Fail,
    /// `EAI_AGAIN`: no answer now, as a full cap, a timeout, or a server
    /// failure leaves it; asking again may answer.
    Again,
}

/// The answer a lookup waits for, shared with the query that sets it.
type Answer = Arc<Mutex<Option<Result<Vec<IpAddr>, LookupError>>>>;

/// One lookup in flight, then its answer.
pub struct NameLookup {
    name: String,
    /// Whether the name spelled an address, which answers as itself.
    literal: bool,
    answer: Answer,
    wait: Arc<WaitQueueHead>,
    /// The query under way, moved by whoever asks for the answer and
    /// cancelled as the lookup drops.
    query: Option<Task>,
}

impl NameLookup {
    /// A lookup of `name` through `resolver`, charged to
    /// `open_connections` and spending one of `budget` before the
    /// query leaves; a full count or a spent budget answers at once as a
    /// temporary failure, asking no resolver. A recorded run traces the
    /// guest's query as `net:name_lookup` until it answers.
    pub(crate) fn start(
        resolver: &dyn Resolver,
        name: String,
        open_connections: &Arc<OpenConnections>,
        budget: &ConnectionBudget,
    ) -> Result<Arc<Self>, LookupError> {
        let span = Span::enter(
            "net:name_lookup",
            &[(Key::Borrowed("name"), Value::text(name.as_str()))],
        );
        let charge = try_charge(open_connections)
            .ok_or(LookupError::Again)
            .and_then(|charge| {
                budget
                    .spend()
                    .map(|()| charge)
                    .map_err(|_| LookupError::Again)
            });
        match charge {
            Ok(charge) => Ok(Self::query(
                resolver,
                name,
                Arc::new(charge),
                span.map(Span::detach),
            )),
            Err(error) => {
                if let Some(span) = span {
                    span.exit(&payload_of(&Err(error)));
                }
                Err(error)
            }
        }
    }

    /// A lookup of `name` through `resolver` holding `charge`, which its
    /// caller already made, its query sent on the asking thread. The query
    /// holds the charge until it answers or the lookup drops and cancels it,
    /// so a lookup nobody waits for gives its charge back at once. A name no
    /// query carries has no address, whatever the Resolver.
    pub(crate) fn start_holding(
        resolver: &dyn Resolver,
        name: String,
        charge: Arc<ConnectionCharge>,
    ) -> Arc<Self> {
        if !fits_query(&name) {
            return Self::with_answer(name, Err(LookupError::NoName));
        }
        Self::query(resolver, name, charge, None)
    }

    /// As `start_holding`, closing `span` with the answer as it arrives.
    fn query(
        resolver: &dyn Resolver,
        name: String,
        charge: Arc<ConnectionCharge>,
        span: Option<Span>,
    ) -> Arc<Self> {
        let answer = Answer::default();
        let wait = Arc::<WaitQueueHead>::default();
        let resolution = resolver.resolve(&name);
        let query = Task::new(
            {
                let (answer, wait) = (answer.clone(), wait.clone());
                async move {
                    let _charge = charge;
                    let outcome = match resolution.await {
                        Ok(addresses) if addresses.is_empty() => Err(LookupError::NoName),
                        Ok(mut addresses) => {
                            // Each real address once, so each takes one virtual one.
                            let mut ip_set = HashSet::new();
                            addresses.retain(|ip| ip_set.insert(*ip));
                            Ok(addresses)
                        }
                        other => other,
                    };
                    if let Some(span) = span {
                        span.exit(&payload_of(&outcome));
                    }
                    *answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(outcome);
                    wait.wake_up();
                }
            },
            wait.clone(),
        );
        query.poll();
        Arc::new(Self {
            name,
            literal: false,
            answer,
            wait,
            query: Some(query),
        })
    }

    /// A lookup answered at once, with no query, as a refused name is.
    pub(crate) fn with_answer(name: String, answer: Result<Vec<IpAddr>, LookupError>) -> Arc<Self> {
        Arc::new(Self {
            name,
            literal: false,
            answer: Arc::new(Mutex::new(Some(answer))),
            wait: Arc::default(),
            query: None,
        })
    }

    /// A lookup of a name spelling `ip`, answered as `ip` itself.
    pub(crate) fn from_address(ip: IpAddr) -> Arc<Self> {
        Arc::new(Self {
            name: ip.to_string(),
            literal: true,
            answer: Arc::new(Mutex::new(Some(Ok(vec![ip])))),
            wait: Arc::default(),
            query: None,
        })
    }

    /// Whether the name spelled an address, answered as itself rather than
    /// at a virtual one.
    pub(crate) fn is_literal(&self) -> bool {
        self.literal
    }

    /// The answer for a request waiting on the lookup. The request stands on
    /// the lookup's wait queue before the query moves, as `LookupFile` does,
    /// so a wake that comes meanwhile reaches it.
    pub(crate) fn poll_answer(
        &self,
        cx: &mut Context<'_>,
    ) -> Poll<Result<Vec<IpAddr>, LookupError>> {
        self.wait.add(cx.waker());
        self.answer().map_or(Poll::Pending, Poll::Ready)
    }

    /// The name looked up, normalized.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The real addresses the name resolved to, or why it has none; `None`
    /// while the lookup is under way. Asking moves the query on.
    pub fn answer(&self) -> Option<Result<Vec<IpAddr>, LookupError>> {
        if let Some(query) = &self.query {
            query.poll();
        }
        self.answer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Allocate the lookup's file, opened as `cred`, as `anon_inode_getfile`
    /// does: a poll finds it readable once the lookup answers.
    pub fn alloc_file(self: &Arc<Self>, cred: &Arc<Cred>) -> File {
        let how = OpenHow {
            read: true,
            ..OpenHow::default()
        };
        anon_inode_getfile(Box::new(LookupFile(self.clone())), &how, cred)
    }
}

/// What a `net:name_lookup` exit says of `answer`: the real addresses, or
/// the failure.
fn payload_of(answer: &Result<Vec<IpAddr>, LookupError>) -> Vec<(Key, Value)> {
    match answer {
        Ok(addresses) => vec![(
            Key::Borrowed("addresses"),
            Value::List(
                addresses
                    .iter()
                    .map(|ip| Value::text(ip.to_string()))
                    .collect(),
            ),
        )],
        Err(error) => vec![(
            EXCEPTION,
            Value::exception("LookupError", format!("{error:?}")),
        )],
    }
}

/// What answers for a lookup's file.
struct LookupFile(Arc<NameLookup>);

impl FileOperations for LookupFile {
    fn poll(&self, _mode: FMode, table: Option<&mut PollTable>) -> PollMask {
        poll_wait(&self.0.wait, table);
        match self.0.answer() {
            Some(_) => PollMask::IN,
            None => PollMask::default(),
        }
    }

    fn is_stream(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;
    use std::task::{Wake, Waker};
    use std::time::Duration;

    use super::super::connections::{try_charge, try_charge_within};
    use super::super::stack::testing::StallsLookups;
    use super::super::testing::ResolvesNames;
    use super::*;
    use crate::reactor::testing::Tells;
    use crate::reactor::{Reactor, Ready};

    // @behavior NW-085
    #[test]
    fn a_dropped_lookup_cancels_its_query_and_is_uncharged_at_both_counts_at_once() {
        let (tx, _) = mpsc::channel();
        let resolver = Arc::new(StallsLookups::new(tx));
        let invocation = OpenConnections::new(Some(1));
        let process = OpenConnections::new(Some(1));
        let charge = try_charge_within(&invocation, &process).expect("both counts have room");
        let lookup = NameLookup::start_holding(&*resolver, "slow.test".into(), Arc::new(charge));
        drop(lookup);
        assert_eq!(
            (
                try_charge_within(&invocation, &process).is_some(),
                resolver.cancellations()
            ),
            (true, 1),
            "a lookup dropped while its resolver has not answered must cancel the resolver's \
             query and leave the invocation's count and the process's at once"
        );
    }

    /// A resolver whose query wakes its own task as it is polled, as one that
    /// dropped a stray reply does, and answers on its third poll.
    struct YieldsTwice;

    impl Resolver for YieldsTwice {
        fn resolve(&self, _name: &str) -> Resolving {
            let mut polls = 0;
            Box::pin(std::future::poll_fn(move |cx| {
                polls += 1;
                if polls > 2 {
                    return Poll::Ready(Ok(vec!["127.0.0.1".parse().unwrap()]));
                }
                cx.waker().wake_by_ref();
                Poll::Pending
            }))
        }
    }

    /// A request's task that tells as it is woken.
    struct TellsWoken(Mutex<mpsc::Sender<()>>);

    impl Wake for TellsWoken {
        fn wake(self: Arc<Self>) {
            let _ = self.0.lock().unwrap().send(());
        }
    }

    // @behavior NW-308
    #[test]
    fn a_request_hears_a_wake_that_comes_as_it_polls_its_lookup() {
        let charge = try_charge(&OpenConnections::new(None)).expect("the count has room");
        let lookup = NameLookup::start_holding(&YieldsTwice, "app.test".into(), Arc::new(charge));
        let (tx, rx) = mpsc::channel();
        let waker = Waker::from(Arc::new(TellsWoken(Mutex::new(tx))));
        let first = lookup.poll_answer(&mut Context::from_waker(&waker));
        let heard = rx.try_recv().is_ok();
        let second = lookup.poll_answer(&mut Context::from_waker(&waker));
        assert_eq!(
            (first, heard, second),
            (
                Poll::Pending,
                true,
                Poll::Ready(Ok(vec!["127.0.0.1".parse().unwrap()]))
            ),
            "an HTTP request whose host's lookup drops a stray reply must be woken to take the \
             answer that follows, never left asleep until its timeout"
        );
    }

    // @behavior NW-250
    #[test]
    fn a_request_to_a_name_no_dns_query_carries_asks_no_resolver() {
        let resolver = ResolvesNames {
            answers: Mutex::new(vec!["127.0.0.1".parse().unwrap()]),
            ..ResolvesNames::default()
        };
        let answers = [254, 253].map(|len| {
            let charge = try_charge(&OpenConnections::new(None)).expect("the count has room");
            NameLookup::start_holding(&resolver, "a".repeat(len), Arc::new(charge)).answer()
        });
        assert_eq!(
            (answers, resolver.lookups.load(Ordering::SeqCst)),
            (
                [
                    Some(Err(LookupError::NoName)),
                    Some(Ok(vec!["127.0.0.1".parse().unwrap()]))
                ],
                1
            ),
            "an HTTP request to a 254-byte host, past the 255 bytes a DNS query carries, must \
             fail without asking the resolver, while a 253-byte one is asked"
        );
    }

    // @behavior OB-081
    #[test]
    fn a_lookup_the_guest_gives_up_closes_its_span_as_forced_as_it_gives_up() {
        use crate::trace::testing::first_exit;
        use crate::trace::{FORCED_EXIT, Recorder, TraceBuffer};
        let (tx, _) = mpsc::channel();
        let buffer = Arc::new(TraceBuffer::new());
        let recorder: Arc<dyn Recorder> = buffer.clone();
        crate::sched::run_task(None, None, Some(recorder), || {
            let lookup = NameLookup::start(
                &StallsLookups::new(tx),
                "slow.test".into(),
                &OpenConnections::new(None),
                &ConnectionBudget::new(None),
            )
            .expect("an uncapped lookup starts");
            drop(lookup);
            buffer.enter("after", None, &[]);
        });
        let events = buffer.finish().events;
        let exit = first_exit(
            events.iter().take_while(|e| e.name != "after"),
            "net:name_lookup",
        )
        .map(|exit| exit.payload.clone());
        assert_eq!(
            exit,
            Some(FORCED_EXIT.to_vec()),
            "a guest's lookup dropped before its resolver answered must close its \
             net:name_lookup span as forced as it is dropped"
        );
    }

    /// A resolver whose query holds each poll until the test lets it go, as a
    /// slow certificate check holds the thread polling it, telling as it
    /// starts.
    struct TakesLong {
        polled_tx: Mutex<mpsc::Sender<()>>,
        release_rx: Arc<Mutex<mpsc::Receiver<()>>>,
    }

    impl Resolver for TakesLong {
        fn resolve(&self, _name: &str) -> Resolving {
            let polled_tx = self.polled_tx.lock().unwrap().clone();
            let release_rx = self.release_rx.clone();
            Box::pin(std::future::poll_fn(move |_| {
                let _ = polled_tx.send(());
                // The test lets go once it heard the other socket, or drops
                // its end as it fails.
                let _ = release_rx.lock().unwrap().recv();
                Poll::Ready(Ok(Vec::new()))
            }))
        }
    }

    // One sandbox's lookup taking long holds only the thread that waits on
    // it, so another sandbox's socket hears its peer at once.
    // @behavior NW-236
    #[test]
    fn a_slow_lookup_delays_no_other_socket() {
        let (polled_tx, polled_rx) = mpsc::channel();
        let invocation = OpenConnections::new(None);
        let charge = try_charge(&invocation).expect("the count has room");
        let (release_tx, release_rx) = mpsc::channel();
        let resolver = Arc::new(TakesLong {
            polled_tx: Mutex::new(polled_tx),
            release_rx: Arc::new(Mutex::new(release_rx)),
        });
        let asker = std::thread::spawn(move || {
            let lookup =
                NameLookup::start_holding(&*resolver, "slow.test".into(), Arc::new(charge));
            while lookup.answer().is_none() {}
        });
        polled_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the lookup's query is polled");
        let (tx, rx) = mpsc::channel();
        let ready: Arc<dyn Ready> = Arc::new(Tells(Mutex::new(tx)));
        let addr = "127.0.0.1:0".parse().unwrap();
        let mut socket = mio::net::UdpSocket::bind(addr).expect("a UDP socket binds");
        let _registration = Reactor::current()
            .expect("a reactor starts")
            .register(&mut socket, Arc::downgrade(&ready), false)
            .expect("the socket registers");
        while rx.try_recv().is_ok() {}
        std::net::UdpSocket::bind(addr)
            .expect("a UDP socket binds")
            .send_to(b"x", socket.local_addr().unwrap())
            .expect("the datagram goes");
        let heard = rx.recv_timeout(crate::sched::testing::MAX_WAIT).is_ok();
        drop(release_tx);
        crate::sched::testing::join("the asking thread", asker);
        assert!(
            heard,
            "a socket whose peer sent must be woken while another Sandbox's lookup is held in \
             its resolver, since only the thread waiting on that lookup polls it"
        );
    }
}
