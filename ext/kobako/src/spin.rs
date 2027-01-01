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
/// `MAX` would have been met by a longer spin, so the window doubles; one
/// met later was never worth a spin, so it halves, and closes below `MIN`.
/// It starts closed. The window only sizes a spin; `Spinners::spin` keeps
/// the other half of KVM's rule, that a poll leaves its CPU to other work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Window(Duration);

impl Window {
    /// The shortest window worth opening, as KVM's `halt_poll_ns_grow_start`.
    const MIN: Duration = Duration::from_micros(10);

    /// The longest window, as KVM's `halt_poll_ns` on x86: past it a sleep
    /// and a wakeup cost less than the spin.
    const MAX: Duration = Duration::from_micros(200);

    pub(crate) const fn new() -> Self {
        Self(Duration::ZERO)
    }

    /// The window resized for a wait that slept and was met, `wait` long.
    pub(crate) fn resize(self, wait: Duration) -> Self {
        if wait <= self.0 {
            // The spin was refused or lost a race; a spin this long meets it.
            self
        } else if wait > Self::MAX {
            let half = self.0 / 2;
            Self(if half < Self::MIN {
                Duration::ZERO
            } else {
                half
            })
        } else if wait < Self::MAX {
            Self((self.0 * 2).clamp(Self::MIN, Self::MAX))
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
    max: usize,
}

impl Spinners {
    pub(crate) fn new() -> Self {
        Self {
            count: AtomicUsize::new(0),
            max: thread::available_parallelism().map_or(1, |cpus| (cpus.get() / 2).max(1)),
        }
    }

    /// Look for `filled` for `window`, unless the limit is reached.
    ///
    /// On Linux the spin gives its CPU to whatever else can run there after
    /// each round of looks, as KVM ends a halt poll once its CPU has another
    /// task to run: a spin that kept the CPU would hold back the side it
    /// waits on, and a guest calling out often enough would take the CPUs of
    /// every other process. A process cannot read a CPU's run queue as KVM
    /// does, so it yields, which returns at once where nothing else waits.
    /// Other hosts' schedulers take the CPU from a spin themselves, and a
    /// yield there costs more than the looks it sits between.
    pub(crate) fn spin(&self, filled: &AtomicBool, window: Window) {
        if window.0.is_zero() {
            return;
        }
        if self.count.fetch_add(1, Ordering::AcqRel) < self.max {
            let start = Instant::now();
            'spin: while start.elapsed() < window.0 {
                for _ in 0..LOOKS {
                    if filled.load(Ordering::Acquire) {
                        break 'spin;
                    }
                    std::hint::spin_loop();
                }
                #[cfg(target_os = "linux")]
                thread::yield_now();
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
            window.resize(window.0 + Duration::from_micros(5))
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
            Window::new().resize(LATE),
            Window(Duration::ZERO),
            "a wait met long after it slept must leave the next one sleeping at once"
        );
        assert_eq!(
            after_near_misses(1),
            Window(Window::MIN),
            "a wait met soon after it slept must have the next one spin first"
        );
    }

    #[test]
    fn a_wait_spins_twice_as_long_each_time_one_is_met_soon_after_the_spin() {
        assert_eq!(
            after_near_misses(3),
            Window(Window::MIN * 4),
            "each wait met soon after its spin must double the next spin"
        );
        assert_eq!(
            after_near_misses(6),
            Window(Window::MAX),
            "a spin must never grow past its limit"
        );
    }

    #[test]
    fn a_wait_spins_half_as_long_each_time_one_is_met_late_and_then_not_at_all() {
        let open = after_near_misses(6);
        assert_eq!(
            open.resize(LATE),
            Window(Window::MAX / 2),
            "a wait met long after its spin must halve the next spin"
        );
        let window = (0..12).fold(open, |window, _| window.resize(LATE));
        assert_eq!(
            window,
            Window(Duration::ZERO),
            "waits met long after their spin must end the spinning"
        );
    }

    #[test]
    fn a_wait_met_within_its_spin_though_it_slept_leaves_the_spin_as_long() {
        let open = after_near_misses(3);
        assert_eq!(
            open.resize(Duration::from_micros(5)),
            open,
            "a wait that slept because no spin was allowed must not change the next spin"
        );
    }

    #[test]
    fn a_spin_ends_once_its_window_passes_with_nothing_handed_over() {
        let spinners = Spinners::new();
        let filled = AtomicBool::new(false);
        let start = Instant::now();
        spinners.spin(&filled, Window(Window::MAX));
        let elapsed = start.elapsed();
        assert!(
            elapsed >= Window::MAX,
            "a spin must last its window when nothing is handed over, and lasted {elapsed:?}"
        );
        assert_eq!(
            spinners.count.load(Ordering::Acquire),
            0,
            "a spin that ended must no longer count among those spinning"
        );
    }

    /// How many times the calling thread has been switched off its CPU.
    #[cfg(target_os = "linux")]
    fn switches() -> i64 {
        // SAFETY: `getrusage` fills the zeroed `rusage` it is handed.
        unsafe {
            let mut usage: libc::rusage = std::mem::zeroed();
            libc::getrusage(libc::RUSAGE_THREAD, &mut usage);
            usage.ru_nvcsw + usage.ru_nivcsw
        }
    }

    /// Keep the calling thread, and each it spawns, to the CPU it runs on.
    #[cfg(target_os = "linux")]
    fn keep_to_one_cpu() {
        // SAFETY: the set is zeroed before one CPU is added to it, and both
        // calls act on the calling thread alone.
        unsafe {
            let mut cpus: libc::cpu_set_t = std::mem::zeroed();
            let cpu = usize::try_from(libc::sched_getcpu()).expect("the thread runs on some CPU");
            libc::CPU_SET(cpu, &mut cpus);
            let status = libc::sched_setaffinity(0, size_of::<libc::cpu_set_t>(), &cpus);
            assert_eq!(status, 0, "the test could not keep its thread to one CPU");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_spin_gives_its_cpu_to_a_thread_that_can_run_there() {
        use std::sync::Arc;

        keep_to_one_cpu();
        let running = Arc::new(AtomicBool::new(false));
        let ended = Arc::new(AtomicBool::new(false));
        let rival = {
            let (running, ended) = (Arc::clone(&running), Arc::clone(&ended));
            thread::spawn(move || {
                running.store(true, Ordering::Release);
                while !ended.load(Ordering::Acquire) {
                    std::hint::spin_loop();
                }
            })
        };
        while !running.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(1));
        }

        let spinners = Spinners::new();
        let filled = AtomicBool::new(false);
        let switch_counts: Vec<i64> = (0..8)
            .map(|_| {
                let before = switches();
                spinners.spin(&filled, Window(Window::MAX));
                switches() - before
            })
            .collect();
        ended.store(true, Ordering::Release);
        rival.join().expect("the rival thread must end");

        // A virtual machine paused for a whole window can end a spin before
        // its first look, so one spin alone settles nothing.
        let gave = switch_counts.iter().filter(|&&times| times > 0).count();
        assert!(
            gave > switch_counts.len() / 2,
            "most spins must leave their CPU to a thread waiting to run there, and left it {switch_counts:?} times"
        );
    }

    #[test]
    fn a_spin_ends_at_once_where_something_was_handed_over() {
        let spinners = Spinners::new();
        let filled = AtomicBool::new(true);
        let start = Instant::now();
        spinners.spin(&filled, Window(Duration::from_secs(5)));
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "a spin must end as soon as what it looks for is there"
        );
    }
}
