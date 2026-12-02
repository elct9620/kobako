//! How long a wait looks for what it waits on before it sleeps.
//!
//! A wait spins where what it waits on has lately come sooner than a sleep
//! and a wakeup take, as an adaptive mutex spins while its owner is on a CPU.
//! Each thread measures that from its own waits rather than from what the
//! other side does: whether a woken side is soon there differs by where the
//! host's scheduler places it, which no wait can tell beforehand.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// How long one thread's wait spins, sized by how its last waits ended as KVM
/// sizes a virtual CPU's halt polling: a wait that slept and was met within
/// `LIMIT` would have been met by a longer spin, so the window doubles; one
/// met later was never worth a spin, so it halves, and closes below `FLOOR`.
/// It starts closed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Window(Duration);

impl Window {
    /// The shortest window worth opening, as KVM's `halt_poll_ns_grow_start`.
    const FLOOR: Duration = Duration::from_micros(10);

    /// The longest window, as KVM's `halt_poll_ns` on x86: past it a sleep
    /// and a wakeup cost less than the spin.
    const LIMIT: Duration = Duration::from_micros(200);

    pub(crate) const fn new() -> Self {
        Self(Duration::ZERO)
    }

    /// The window after a wait that slept, met `waited` after it began.
    pub(crate) fn after_sleep(self, waited: Duration) -> Self {
        if waited <= self.0 {
            // The spin was refused or lost a race; a spin this long meets it.
            self
        } else if waited > Self::LIMIT {
            let half = self.0 / 2;
            Self(if half < Self::FLOOR {
                Duration::ZERO
            } else {
                half
            })
        } else if waited < Self::LIMIT {
            Self((self.0 * 2).clamp(Self::FLOOR, Self::LIMIT))
        } else {
            self
        }
    }
}

/// How many times a spin looks before it reads the clock again.
const LOOKS: u32 = 32;

/// The waits of this process spinning at once, at most half its CPUs, as Go's
/// scheduler keeps its spinning threads to half the busy processors in
/// `findRunnable`: a spinning wait holds a CPU the side it waits on may need.
/// A wait past the limit sleeps at once. Unlike Go, the limit counts every CPU
/// rather than the busy ones, as kobako sees no run queue.
pub(crate) struct Spinners {
    count: AtomicUsize,
    limit: usize,
}

impl Spinners {
    pub(crate) fn new() -> Self {
        Self {
            count: AtomicUsize::new(0),
            limit: thread::available_parallelism().map_or(1, |cpus| (cpus.get() / 2).max(1)),
        }
    }

    /// Look for `filled` for `window`, unless the limit is reached.
    pub(crate) fn spin(&self, filled: &AtomicBool, window: Window) {
        if window.0.is_zero() {
            return;
        }
        if self.count.fetch_add(1, Ordering::AcqRel) < self.limit {
            let begun = Instant::now();
            'spin: while begun.elapsed() < window.0 {
                for _ in 0..LOOKS {
                    if filled.load(Ordering::Acquire) {
                        break 'spin;
                    }
                    std::hint::spin_loop();
                }
            }
        }
        self.count.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LATE: Duration = Duration::from_millis(1);

    /// The window after `misses` waits in a row, each met just after its
    /// spin ended.
    fn after_near_misses(misses: usize) -> Window {
        (0..misses).fold(Window::new(), |window, _| {
            window.after_sleep(window.0 + Duration::from_micros(5))
        })
    }

    #[test]
    fn a_wait_spins_for_nothing_until_one_was_met_soon_after_it_slept() {
        assert_eq!(
            Window::new(),
            Window(Duration::ZERO),
            "a thread's first wait must sleep at once"
        );
        assert_eq!(
            Window::new().after_sleep(LATE),
            Window(Duration::ZERO),
            "a wait met long after it slept must leave the next one sleeping at once"
        );
        assert_eq!(
            after_near_misses(1),
            Window(Window::FLOOR),
            "a wait met soon after it slept must have the next one spin first"
        );
    }

    #[test]
    fn a_wait_spins_twice_as_long_each_time_one_is_met_soon_after_the_spin() {
        assert_eq!(
            after_near_misses(3),
            Window(Window::FLOOR * 4),
            "each wait met soon after its spin must double the next spin"
        );
        assert_eq!(
            after_near_misses(6),
            Window(Window::LIMIT),
            "a spin must never grow past its limit"
        );
    }

    #[test]
    fn a_wait_spins_half_as_long_each_time_one_is_met_late_and_then_not_at_all() {
        let open = after_near_misses(6);
        assert_eq!(
            open.after_sleep(LATE),
            Window(Window::LIMIT / 2),
            "a wait met long after its spin must halve the next spin"
        );
        let closed = (0..12).fold(open, |window, _| window.after_sleep(LATE));
        assert_eq!(
            closed,
            Window(Duration::ZERO),
            "waits met long after their spin must end the spinning"
        );
    }

    #[test]
    fn a_wait_met_within_its_spin_though_it_slept_leaves_the_spin_as_long() {
        let open = after_near_misses(3);
        assert_eq!(
            open.after_sleep(Duration::from_micros(5)),
            open,
            "a wait that slept because no spin was allowed must not change the next spin"
        );
    }

    #[test]
    fn a_spin_ends_once_its_window_passes_with_nothing_handed_over() {
        let spinners = Spinners::new();
        let filled = AtomicBool::new(false);
        let begun = Instant::now();
        spinners.spin(&filled, Window(Window::LIMIT));
        let spun = begun.elapsed();
        assert!(
            spun >= Window::LIMIT,
            "a spin must last its window when nothing is handed over, and lasted {spun:?}"
        );
        assert_eq!(
            spinners.count.load(Ordering::Acquire),
            0,
            "a spin that ended must no longer count among those spinning"
        );
    }

    #[test]
    fn a_spin_ends_at_once_where_something_was_handed_over() {
        let spinners = Spinners::new();
        let filled = AtomicBool::new(true);
        let begun = Instant::now();
        spinners.spin(&filled, Window(Duration::from_secs(5)));
        assert!(
            begun.elapsed() < Duration::from_secs(1),
            "a spin must end as soon as what it looks for is there"
        );
    }
}
