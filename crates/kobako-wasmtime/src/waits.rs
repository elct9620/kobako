//! How long a test waits on another thread, and how many waits its own
//! thread makes. A process registers one Parker, so every test here shares
//! the one this module registers, and each counts only the waits of the
//! thread that asked.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};

use kobako_runtime::sched::{own_parker, register_parker, Parker, ThreadParker};

thread_local! {
    static COUNTS: RefCell<Option<Arc<AtomicUsize>>> = const { RefCell::new(None) };
    /// Set to let any signal end this thread's waits, as a frontend whose
    /// thread runs host code makes them.
    pub(crate) static INTERRUPTIBLE: Cell<bool> = const { Cell::new(false) };
}

struct CountsWaits;

/// One wait's parker, counted the first time the wait sleeps.
struct CountsSleeps {
    parker: Arc<dyn ThreadParker>,
    counts: Option<Arc<AtomicUsize>>,
    slept: AtomicBool,
}

impl ThreadParker for CountsSleeps {
    fn park(&self, until: Option<Instant>) {
        if let Some(counts) = &self.counts {
            if !self.slept.swap(true, Ordering::SeqCst) {
                counts.fetch_add(1, Ordering::SeqCst);
            }
        }
        self.parker.park(until);
    }

    fn unpark(&self) {
        self.parker.unpark();
    }
}

impl Parker for CountsWaits {
    fn thread(&self) -> Arc<dyn ThreadParker> {
        Arc::new(CountsSleeps {
            parker: own_parker(),
            counts: COUNTS.with(|counts| counts.borrow().clone()),
            slept: AtomicBool::new(false),
        })
    }

    fn is_interruptible(&self) -> bool {
        INTERRUPTIBLE.with(Cell::get)
    }
}

/// The longest a test waits for another thread, so what never arrives fails
/// the test instead of hanging the suite.
pub(crate) const MAX_WAIT: Duration = Duration::from_secs(10);

/// Wait until `arrived`, sleeping a millisecond between looks so the thread
/// awaited has the CPU, and fail the test with `what` past `MAX_WAIT`.
pub(crate) fn wait_until(what: &str, mut arrived: impl FnMut() -> bool) {
    let started = Instant::now();
    while !arrived() {
        assert!(
            started.elapsed() < MAX_WAIT,
            "{what} did not happen within {MAX_WAIT:?}"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Counts each wait this thread makes from now on, starting at zero.
pub(crate) fn count_waits() -> Arc<AtomicUsize> {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| {
        assert!(
            register_parker(Box::new(CountsWaits)).is_ok(),
            "another Parker was registered first; register only this one in the crate's tests"
        );
    });
    let counts = Arc::<AtomicUsize>::default();
    COUNTS.with(|held| *held.borrow_mut() = Some(counts.clone()));
    counts
}
