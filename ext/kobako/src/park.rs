//! How each thread of a Ruby process sleeps for the runtime and is woken.
//!
//! A Ruby `Thread` sleeps in a wait that is Ruby's own, on a pipe another
//! thread writes to wake it: Ruby gives the GVL up for it, schedules the
//! `Thread` as it does any `Thread` waiting on a descriptor, and raises into it
//! as the host app's own mask allows. A guest's thread is no `Thread` of Ruby's
//! and sleeps on a parker of its own, its caller giving the GVL up for it
//! where the run keeps the GVL.
//!
//! Windows has no wait on a pipe that another thread ends at once, and a
//! `Fiber` scheduler would run the `Thread`'s other `Fiber`s under a lock wait, as
//! one task. There a `Thread` sleeps on a parker of its own with the GVL given
//! up around it.

use std::sync::Arc;
use std::time::Instant;

use kobako_runtime::sched::{self, Parker, Task, ThreadParker};
use magnus::Error as MagnusError;

use super::current;
use super::gvl;
use super::handoff;
use super::run;

/// What a Ruby `Thread` sleeps on, made on that `Thread` while it holds the GVL.
pub(crate) enum RubyParker {
    /// A pipe the `Thread` waits on through Ruby.
    #[cfg(unix)]
    Pipe(pipe::WaitPipe),
    /// A parker of the `Thread`'s own, slept on with the GVL given up.
    Own(Arc<dyn ThreadParker>),
}

impl RubyParker {
    /// What a run's caller sleeps on while it waits for its guest. A `Fiber`
    /// scheduler takes the wait on a pipe, so the `Thread`'s other `Fiber`s run.
    pub(crate) fn for_run() -> Self {
        Self::pipe().unwrap_or_else(Self::own)
    }

    /// What a `Thread` sleeps on while it waits for a lock or an event of the
    /// runtime's. Under a `Fiber` scheduler the whole `Thread` waits, as its
    /// `Fiber`s outside any run are one task to a lock.
    fn for_wait() -> Self {
        // SAFETY: the caller holds the GVL, and the call only reads the
        // calling `Fiber`'s scheduler.
        let scheduled =
            unsafe { rb_sys::rb_fiber_scheduler_current() } != rb_sys::Qnil as rb_sys::VALUE;
        if scheduled {
            return Self::own();
        }
        Self::pipe().unwrap_or_else(Self::own)
    }

    /// A pipe to wait on, or `None` where the platform has no such wait or
    /// the process has no descriptor left for one.
    fn pipe() -> Option<Self> {
        #[cfg(unix)]
        return pipe::WaitPipe::take().map(Self::Pipe);
        #[cfg(not(unix))]
        None
    }

    fn own() -> Self {
        Self::Own(sched::own_parker())
    }

    /// Sleep the `Thread` until `unpark` or `until`, or until Ruby wakes it,
    /// answering what Ruby raised into the wait. A run that already holds
    /// what ends it is interrupted first, so its waits end.
    pub(crate) fn wait(&self, until: Option<Instant>) -> Result<(), MagnusError> {
        run::interrupt_if_pending(&Task::current());
        match self {
            #[cfg(unix)]
            Self::Pipe(pipe) => pipe.wait(until).map(drop),
            Self::Own(parker) => {
                gvl::without_gvl(None, parker.as_ref(), true, || parker.park(until))
            }
        }
    }

    /// End the `Thread`'s sleep, from any thread.
    pub(crate) fn unpark(&self) {
        match self {
            #[cfg(unix)]
            Self::Pipe(pipe) => pipe.wake(),
            Self::Own(parker) => parker.unpark(),
        }
    }
}

impl ThreadParker for RubyParker {
    /// Sleep for a wait of the runtime's. What Ruby raises into the sleep is
    /// kept for the entry that made the call, and what Ruby wakes the `Thread`
    /// for is a signal pending on its task, which ends the wait for that
    /// entry to take. Ruby ends a sleep it holds something for at once, and
    /// only the entry's asking lets it go, so a sleep that Ruby ended is a
    /// signal too.
    fn park(&self, until: Option<Instant>) {
        let task = Task::current();
        run::interrupt_if_pending(&task);
        match self {
            #[cfg(unix)]
            Self::Pipe(pipe) => match pipe.wait(until) {
                Ok(true) => {}
                Ok(false) => task.signal(),
                Err(error) => {
                    current::keep(error);
                    task.signal();
                }
            },
            Self::Own(parker) => {
                // Ruby raises nothing into a sleep no scheduler takes over.
                let _ =
                    gvl::without_gvl(Some(&task), parker.as_ref(), false, || parker.park(until));
            }
        }
    }

    fn unpark(&self) {
        RubyParker::unpark(self);
    }
}

/// What a guest's thread sleeps on for one wait: a parker of its own, its
/// caller giving the GVL up around each sleep where the run keeps the GVL.
struct GuestParker {
    parker: Arc<dyn ThreadParker>,
    wait: handoff::CountedWait,
}

impl ThreadParker for GuestParker {
    fn park(&self, until: Option<Instant>) {
        self.wait.count_sleep();
        handoff::wait_releasing(&mut || self.parker.park(until));
    }

    fn unpark(&self) {
        self.parker.unpark();
    }
}

/// How this process's threads sleep, by whose each is.
pub(crate) struct RubyThreads;

impl Parker for RubyThreads {
    fn thread(&self) -> Arc<dyn ThreadParker> {
        if handoff::is_on_guest() {
            return Arc::new(GuestParker {
                parker: sched::own_parker(),
                wait: handoff::CountedWait::for_guest(),
            });
        }
        if current::is_on_ruby_thread() {
            return Arc::new(RubyParker::for_wait());
        }
        sched::own_parker()
    }

    fn current(&self) -> Option<Task> {
        current::task()
    }

    /// A Ruby `Thread` has nobody to ask Ruby what woke it while it waits, so
    /// any signal ends its wait, and the entry that made the call asks. A
    /// guest's wait is killable: its caller is the one Ruby wakes.
    fn is_interruptible(&self) -> bool {
        current::is_on_ruby_thread()
    }
}

#[cfg(unix)]
mod pipe {
    use std::os::raw::{c_int, c_long, c_void};
    use std::ptr;
    use std::time::Instant;

    use kobako_runtime::fork::ProcessLocal;
    use magnus::Error as MagnusError;

    use crate::gvl::keep_held_jump;

    unsafe extern "C" {
        /// Wait until `fd` is ready for `events` or `timeout` passes, as a
        /// `Thread` waiting on an `IO` does. `ruby/io.h` declares it.
        fn rb_wait_for_single_fd(fd: c_int, events: c_int, timeout: *mut rb_sys::timeval) -> c_int;
    }

    /// A pipe one `Thread` waits on while another thread writes to wake it.
    struct Pipe {
        read: c_int,
        write: c_int,
    }

    impl Pipe {
        /// A pipe neither end of which waits, closed across an `exec`, or
        /// `None` where the process has no descriptor left for one.
        fn open() -> Option<Self> {
            let mut ends = [0 as c_int; 2];
            // SAFETY: `ends` holds the two descriptors `pipe` writes.
            if unsafe { libc::pipe(ends.as_mut_ptr()) } != 0 {
                return None;
            }
            for end in ends {
                // SAFETY: `end` is a descriptor this function just opened.
                unsafe {
                    libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC);
                    libc::fcntl(end, libc::F_SETFL, libc::O_NONBLOCK);
                }
            }
            Some(Self {
                read: ends[0],
                write: ends[1],
            })
        }

        /// Take what was written, so the next wait sleeps.
        fn drain(&self) -> bool {
            let mut buf = [0u8; 64];
            let mut written = false;
            // SAFETY: `buf` is a buffer of its own length, and the read end
            // never waits.
            while unsafe { libc::read(self.read, buf.as_mut_ptr().cast::<c_void>(), buf.len()) } > 0
            {
                written = true;
            }
            written
        }

        /// Wait through Ruby until the pipe is written or `until` passes,
        /// answering what Ruby raised into the wait. A timer writes the pipe
        /// at `until`, as Linux's `schedule_timeout` arms a timer whose
        /// expiry wakes the task: Ruby waits with a limit of its own only as
        /// a call it makes giving the GVL up, which is no wait of Ruby's.
        /// Where the process has no thread for the timer, Ruby's limit
        /// stands in. It answers whether the wait ended for the pipe or its
        /// time, rather than for what Ruby woke the `Thread` for.
        fn wait(&self, until: Option<Instant>) -> Result<bool, MagnusError> {
            if until.is_some_and(|at| at <= Instant::now()) {
                return Ok(true);
            }
            let timer = until.and_then(|at| timer::arm(at, self.write));
            #[cfg_attr(
                target_os = "linux",
                expect(
                    clippy::unnecessary_fallible_conversions,
                    reason = "`tv_usec` is i64 on Linux, where a microsecond part always fits, \
                              and i32 on macOS and Windows, where the conversion can fail"
                )
            )]
            let mut tv = until.filter(|_| timer.is_none()).map(|at| {
                let wait = at.saturating_duration_since(Instant::now());
                rb_sys::timeval {
                    tv_sec: wait.as_secs().try_into().unwrap_or(c_long::MAX),
                    tv_usec: wait
                        .subsec_micros()
                        .try_into()
                        .expect("a microsecond part under a million"),
                }
            });
            let timeout = tv.as_mut().map_or(ptr::null_mut(), ptr::from_mut);
            let read = self.read;
            let outcome = keep_held_jump(|| {
                magnus::rb_sys::protect(|| {
                    // SAFETY: the caller holds the GVL, `read` is open, and
                    // `timeout` is null or points at `tv`, alive across the
                    // call. What Ruby raises lands in this `protect`.
                    unsafe {
                        rb_wait_for_single_fd(read, rb_sys::RB_WAITFD_IN.cast_signed(), timeout)
                    };
                    rb_sys::Qnil as rb_sys::VALUE
                })
            });
            drop(timer);
            let written = self.drain();
            outcome.map(|_| written || until.is_some_and(|at| at <= Instant::now()))
        }

        fn wake(&self) {
            write_one(self.write);
        }
    }

    /// Write the byte that wakes whoever waits on the pipe `write` ends.
    fn write_one(write: c_int) {
        // SAFETY: one byte is read from a buffer of one. A full pipe already
        // wakes its reader, so what the write answers is unused.
        unsafe { libc::write(write, [1u8].as_ptr().cast::<c_void>(), 1) };
    }

    /// The times waits of this process end at, each a pipe one thread writes
    /// once its time comes.
    mod timer {
        use std::collections::BTreeMap;
        use std::os::raw::c_int;
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
        use std::thread;
        use std::time::Instant;

        use kobako_runtime::fork::ProcessLocal;

        /// When each armed wait ends, soonest first, and the pipe to write.
        #[derive(Default)]
        struct Timers {
            due: Mutex<BTreeMap<(Instant, u64), c_int>>,
            changed: Condvar,
        }

        /// This process's timers, their thread started with the first one. A
        /// forked child starts its own, as no thread of its parent's came
        /// with it.
        static TIMERS: ProcessLocal<Arc<Timers>> = ProcessLocal::new();

        static NEXT: AtomicU64 = AtomicU64::new(0);

        impl Timers {
            fn due(&self) -> MutexGuard<'_, BTreeMap<(Instant, u64), c_int>> {
                self.due.lock().unwrap_or_else(PoisonError::into_inner)
            }

            /// Write each pipe as its time comes, sleeping until the soonest.
            fn run(&self) {
                let mut due = self.due();
                loop {
                    let now = Instant::now();
                    while let Some(entry) = due.first_entry().filter(|entry| entry.key().0 <= now) {
                        super::write_one(entry.remove());
                    }
                    let soonest = due.keys().next().map(|(at, _)| *at);
                    due = match soonest {
                        Some(at) => {
                            self.changed
                                .wait_timeout(due, at.saturating_duration_since(now))
                                .unwrap_or_else(PoisonError::into_inner)
                                .0
                        }
                        None => self
                            .changed
                            .wait(due)
                            .unwrap_or_else(PoisonError::into_inner),
                    };
                }
            }
        }

        /// One wait's time, taken back once the wait ended. The timer writes
        /// under the lock a time is taken back under, so it never writes a
        /// pipe its wait is done with.
        pub(super) struct ArmedTimer {
            timers: Arc<Timers>,
            key: (Instant, u64),
        }

        impl Drop for ArmedTimer {
            fn drop(&mut self) {
                self.timers.due().remove(&self.key);
            }
        }

        /// Have the pipe `write` ends written at `at`, or `None` where the
        /// process has no thread for the timer.
        pub(super) fn arm(at: Instant, write: c_int) -> Option<ArmedTimer> {
            let timers = TIMERS.with(|timers| {
                if timers.is_none() {
                    let new_timers = Arc::<Timers>::default();
                    let thread_timers = new_timers.clone();
                    thread::Builder::new()
                        .name("kobako-timer".into())
                        .spawn(move || thread_timers.run())
                        .ok()?;
                    *timers = Some(new_timers);
                }
                timers.clone()
            })?;
            let key = (at, NEXT.fetch_add(1, Ordering::Relaxed));
            timers.due().insert(key, write);
            timers.changed.notify_one();
            Some(ArmedTimer { timers, key })
        }
    }

    impl Drop for Pipe {
        fn drop(&mut self) {
            // SAFETY: both descriptors are this pipe's own, closed once.
            unsafe {
                libc::close(self.read);
                libc::close(self.write);
            }
        }
    }

    /// The one pipe this process keeps while no `Thread` waits on it, so a wait
    /// needs no descriptor a host already short of them could refuse. A
    /// forked child keeps none, as it would share its parent's.
    static KEPT_PIPE: ProcessLocal<Pipe> = ProcessLocal::new();

    /// Keep a pipe ready where the process holds none, as the extension
    /// loads.
    pub(super) fn keep_one() {
        KEPT_PIPE.with(|slot| {
            if slot.is_none() {
                *slot = Pipe::open();
            }
        });
    }

    /// A pipe one `Thread` waits on: the kept one, or one opened for the wait
    /// and closed after it where the kept one is taken.
    pub(crate) struct WaitPipe(Option<Pipe>);

    impl WaitPipe {
        /// A pipe to wait on, or `None` where the kept one is taken and the
        /// process has no descriptor left for another.
        pub(super) fn take() -> Option<Self> {
            KEPT_PIPE
                .with(Option::take)
                .or_else(Pipe::open)
                .map(|pipe| Self(Some(pipe)))
        }

        fn pipe(&self) -> &Pipe {
            self.0.as_ref().expect("a lent pipe stays until dropped")
        }

        pub(super) fn wait(&self, until: Option<Instant>) -> Result<bool, MagnusError> {
            self.pipe().wait(until)
        }

        pub(super) fn wake(&self) {
            self.pipe().wake();
        }
    }

    impl Drop for WaitPipe {
        fn drop(&mut self) {
            let Some(pipe) = self.0.take() else {
                return;
            };
            pipe.drain();
            KEPT_PIPE.with(|slot| {
                if slot.is_none() {
                    *slot = Some(pipe);
                }
            });
        }
    }
}

/// Keep what a `Thread`'s first wait sleeps on ready, as the extension loads.
pub(crate) fn register() {
    #[cfg(unix)]
    pipe::keep_one();
}
