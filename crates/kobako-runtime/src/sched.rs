//! Who is running and how it waits, beneath every lock, as Linux's
//! `kernel/sched` is: a lock asks only for its wait to happen, so nothing
//! above it knows what waiting means to the frontend. A run past its deadline,
//! or one its frontend interrupted, stops waiting, as a fatal signal ends
//! Linux's killable waits, so one Sandbox holding a lock never holds another's
//! thread past that one's own end.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use crate::snapshot::Delays;
use crate::trace::Recorder;
use crate::wait::Waiter;
use crate::Errno;

/// How a thread waits for a lock another thread holds, or for what another
/// thread brings. A frontend whose threads share a lock of their own, as
/// Ruby's threads share the GVL, gives that lock up for the wait, or an owner
/// that needs it to finish never could, as Linux's `schedule` let go of the
/// big kernel lock.
pub trait Blocking: Send + Sync {
    /// Run `wait`, which returns once the lock is taken, the event arrived, or
    /// a signal ended the wait. It runs `wait` inside `interruptible` on a
    /// thread whose signal it can only tell apart where the thread called
    /// from.
    fn wait(&self, wait: &mut dyn FnMut());

    /// The task the calling thread carries out, where the frontend schedules
    /// its own tasks over threads, as a Ruby Fiber's run is its own whatever
    /// thread the Fiber runs on. It is asked wherever the runtime asks who is
    /// running, inside `wait` too, and its answer stands over what the thread
    /// itself carries, as Linux's `current` is what the scheduler last set.
    /// `None` leaves the thread what it carries.
    fn current(&self) -> Option<Current> {
        None
    }
}

static BLOCKING: OnceLock<Box<dyn Blocking>> = OnceLock::new();

/// Have every thread of this process wait through `blocking`, as a frontend
/// says once at startup; a later one is handed back, as
/// `register_filesystem` refuses a second. Without one a thread just waits.
pub fn register_blocking(blocking: Box<dyn Blocking>) -> Result<(), Box<dyn Blocking>> {
    BLOCKING.set(blocking)
}

/// What a wait waits on, as Linux's delay accounting keeps one count for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Resource {
    /// A descriptor: a socket, an HTTP exchange, a lookup.
    Io,
    /// A lock another run holds.
    Lock,
}

/// Run `wait` as this process's threads wait, as a lock's slow path calls
/// `schedule`. The run pauses for the whole of it, and a wait on `resource`
/// counts as its delay, `None` for one that waits on time alone, as a sleep
/// does. Only `wait` itself is the delay: what the `Blocking` does around it,
/// as Ruby's giving the GVL up, is the frontend's to count.
pub(crate) fn schedule(resource: Option<Resource>, wait: &mut dyn FnMut()) {
    let current = Current::get();
    current.pause(|| {
        let mut delayed = || {
            let started = Instant::now();
            wait();
            if let Some(resource) = resource {
                current
                    .state()
                    .pauses
                    .delays
                    .add(resource, started.elapsed());
            }
        };
        match BLOCKING.get() {
            Some(blocking) => blocking.wait(&mut delayed),
            None => delayed(),
        }
    });
}

/// Run `f` as a stretch in which the calling thread's run is not running, as a
/// Linux task sleeping in `schedule` accrues no CPU time: a frontend wraps each
/// call it makes into code of its own, the Host App's, with it. Pauses nest,
/// and the outermost one alone counts.
pub fn pause<T>(f: impl FnOnce() -> T) -> T {
    Current::get().pause(f)
}

/// Run `f` as a stretch in which the calling thread's run runs again inside a
/// pause, as a block a Service yields to runs the guest.
pub(crate) fn resume<T>(f: impl FnOnce() -> T) -> T {
    /// Puts the pause back however `f` ends.
    struct Paused(Current, usize);

    impl Drop for Paused {
        fn drop(&mut self) {
            let mut state = self.0.state();
            state.pausing = self.1;
            if self.1 > 0 {
                state.paused_at = Some(Instant::now());
            }
        }
    }

    let current = Current::get();
    let pausing = {
        let mut state = current.state();
        state.end_pause();
        std::mem::take(&mut state.pausing)
    };
    let _paused = Paused(current, pausing);
    f()
}

/// What one run paused for: the time it was not running, and the part of it
/// each resource took.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct Pauses {
    pub total: Duration,
    pub delays: Delays,
}

/// Who is running, as a lock records Linux's `current` as its owner.
pub(crate) fn current() -> TaskId {
    Current::get().state().id
}

/// A task as a lock knows its owner, the same on every thread carrying the
/// task out, as Linux records a task and never the CPU it ran on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskId(u64);

impl TaskId {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// The task a thread carries out, as Linux's `current`, and when its run is
/// to stop. Every thread carrying it shares one, so a run handed from thread to
/// thread stays one task.
#[derive(Clone)]
pub struct Current(Arc<Mutex<State>>);

struct State {
    id: TaskId,
    task: Task,
    deadline: Option<Instant>,
    /// How many killable stretches the task is inside: a frontend's
    /// around its run, and a run within another where a Filesystem's own call
    /// starts another.
    depth: usize,
    recorder: Option<Arc<dyn Recorder>>,
    /// How many pauses the task is inside, and when the outermost began.
    pausing: usize,
    paused_at: Option<Instant>,
    pauses: Pauses,
}

impl State {
    fn new(id: TaskId) -> Self {
        Self {
            id,
            task: Task::default(),
            deadline: None,
            depth: 0,
            recorder: None,
            pausing: 0,
            paused_at: None,
            pauses: Pauses::default(),
        }
    }

    /// Count the pause under way up to now.
    fn end_pause(&mut self) {
        if let Some(at) = self.paused_at.take() {
            self.pauses.total = self.pauses.total.saturating_add(at.elapsed());
        }
    }
}

thread_local! {
    // What the thread carries out in another's place, while it does.
    static CARRIED: RefCell<Option<Current>> = const { RefCell::new(None) };
    // The thread's own task, carried whenever it carries out no other.
    static OWN: Current = Current::default();
    // Whether the wait the thread is in ends for any signal.
    static INTERRUPTIBLE: Cell<bool> = const { Cell::new(false) };
}

impl Default for Current {
    /// A task nobody carries out yet.
    fn default() -> Self {
        Self(Arc::new(Mutex::new(State::new(TaskId::new()))))
    }
}

impl Current {
    /// A task nobody carries out yet that every lock knows as `owner`, as a
    /// run its frontend starts while `owner` cannot go on until it ends: it
    /// holds what `owner` holds and is refused what `owner` would wait on
    /// itself, while its deadline and interrupts stay its own.
    pub fn with_owner(owner: &Self) -> Self {
        let id = owner.state().id;
        Self(Arc::new(Mutex::new(State::new(id))))
    }

    /// What the calling thread carries out: the task its frontend names, the
    /// one it carries in another's place, or its own.
    pub fn get() -> Self {
        BLOCKING
            .get()
            .and_then(|blocking| blocking.current())
            .or_else(|| CARRIED.with(|carried| carried.borrow().clone()))
            .unwrap_or_else(|| OWN.with(Clone::clone))
    }

    /// Carry this task out on the calling thread while `f` runs, as a thread
    /// taking a run over from another, putting back what it carried before.
    pub fn carry<T>(&self, f: impl FnOnce() -> T) -> T {
        /// Puts back what the thread carried, however `f` ends.
        struct Before(Option<Current>);

        impl Drop for Before {
            fn drop(&mut self) {
                CARRIED.with(|carried| *carried.borrow_mut() = self.0.take());
            }
        }

        let _before = Before(CARRIED.with(|carried| carried.replace(Some(self.clone()))));
        f()
    }

    /// What a frontend interrupts or signals this task through.
    pub fn task(&self) -> Task {
        self.state().task.clone()
    }

    /// The `Recorder` this task's run writes to, as a task carries its perf
    /// context: the task holds it, and `trace` reads it.
    pub(crate) fn recorder(&self) -> Option<Arc<dyn Recorder>> {
        self.state().recorder.clone()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn pause<T>(&self, f: impl FnOnce() -> T) -> T {
        /// Ends the pause however `f` ends.
        struct Pausing<'a>(&'a Current);

        impl Drop for Pausing<'_> {
            fn drop(&mut self) {
                let mut state = self.0.state();
                state.pausing -= 1;
                if state.pausing == 0 {
                    state.end_pause();
                }
            }
        }

        {
            let mut state = self.state();
            if state.pausing == 0 {
                state.paused_at = Some(Instant::now());
            }
            state.pausing += 1;
        }
        let _pausing = Pausing(self);
        f()
    }
}

/// A thread as its frontend may interrupt it from another thread, as a signal
/// reaches a Linux task.
#[derive(Clone, Default)]
pub struct Task {
    interrupted: Arc<AtomicBool>,
    signalled: Arc<AtomicBool>,
    /// The waiter the thread sleeps on, woken by an interrupt as
    /// `signal_wake_up` wakes a sleeping task.
    sleeping: Arc<Mutex<Option<Arc<Waiter>>>>,
}

impl Task {
    /// The calling thread's.
    pub fn current() -> Self {
        Current::get().state().task.clone()
    }

    /// Have every wait of the run this thread carries out stop, as a fatal
    /// signal ends a killable wait; it holds until that run ends.
    pub fn interrupt(&self) {
        self.interrupted.store(true, Ordering::SeqCst);
        self.wake_up();
    }

    /// Leave a signal that is not fatal pending on the thread's run and wake
    /// the wait it sleeps in, as `signal_wake_up` wakes a task for its pending
    /// signal: a killable wait sleeps on and an interruptible one ends. It
    /// holds until `exit_to_user_mode` takes it or that run ends.
    pub fn signal(&self) {
        self.signalled.store(true, Ordering::SeqCst);
        self.wake_up();
    }

    fn wake_up(&self) {
        if let Some(waiter) = self.sleeping().as_ref() {
            waiter.wake();
        }
    }

    fn sleeping(&self) -> std::sync::MutexGuard<'_, Option<Arc<Waiter>>> {
        self.sleeping.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Have an interrupt of the calling thread wake `waiter` while `sleep` runs,
/// as a task sleeping in `TASK_KILLABLE` is woken by a fatal signal.
pub(crate) fn sleep_on<T>(waiter: &Arc<Waiter>, sleep: impl FnOnce() -> T) -> T {
    /// Takes the waiter back however `sleep` ends.
    struct Awake(Task);

    impl Drop for Awake {
        fn drop(&mut self) {
            *self.0.sleeping() = None;
        }
    }

    let task = Task::current();
    *task.sleeping() = Some(waiter.clone());
    let _awake = Awake(task);
    sleep()
}

/// Run `run` as a run that stops waiting once `deadline` passes or its thread
/// is interrupted, as a Linux task stops a killable wait on a fatal signal,
/// its tracepoints writing to `recorder`. A run within another keeps the
/// outer one's interrupt. What the run paused for comes back beside its
/// answer.
pub fn run_task<T>(
    deadline: Option<Instant>,
    recorder: Option<Arc<dyn Recorder>>,
    run: impl FnOnce() -> T,
) -> (T, Pauses) {
    /// The run around this one, put back however `run` ends.
    struct Outer {
        current: Current,
        deadline: Option<Instant>,
        recorder: Option<Arc<dyn Recorder>>,
        pausing: usize,
        paused_at: Option<Instant>,
        pauses: Pauses,
    }

    impl Outer {
        /// Set `deadline` and `recorder` for a run of `current`, keeping
        /// what the run around it had.
        fn enter(
            current: Current,
            deadline: Option<Instant>,
            recorder: Option<Arc<dyn Recorder>>,
        ) -> Self {
            let mut state = current.state();
            let outer = Self {
                current: current.clone(),
                deadline: std::mem::replace(&mut state.deadline, deadline),
                recorder: std::mem::replace(&mut state.recorder, recorder),
                pausing: std::mem::take(&mut state.pausing),
                paused_at: state.paused_at.take(),
                pauses: std::mem::take(&mut state.pauses),
            };
            drop(state);
            outer
        }

        /// What the run this one wraps paused for.
        fn pauses(&self) -> Pauses {
            self.current.state().pauses
        }
    }

    impl Drop for Outer {
        fn drop(&mut self) {
            let mut state = self.current.state();
            state.deadline = self.deadline;
            state.recorder = self.recorder.take();
            state.pausing = self.pausing;
            state.paused_at = self.paused_at;
            state.pauses = self.pauses;
        }
    }

    run_killable(|| {
        let outer = Outer::enter(Current::get(), deadline, recorder);
        let answer = run();
        (answer, outer.pauses())
    })
}

/// Run `run` as a stretch its frontend may interrupt, each wait in it ending
/// as Linux's killable waits do, as a frontend brackets all it does for one
/// call around the run itself. An interrupt landing anywhere in it lasts until
/// the outermost stretch ends, so it stops the waits of the run it was meant
/// for and never those of the thread's next.
pub fn run_killable<T>(run: impl FnOnce() -> T) -> T {
    /// Lets an interrupt go once no stretch is left, however `run` ends.
    struct Stretch(Current);

    impl Drop for Stretch {
        fn drop(&mut self) {
            let mut running = self.0.state();
            running.depth -= 1;
            if running.depth == 0 {
                running.task.interrupted.store(false, Ordering::SeqCst);
                running.task.signalled.store(false, Ordering::SeqCst);
            }
        }
    }

    let current = Current::get();
    current.state().depth += 1;
    let _stretch = Stretch(current);
    run()
}

/// Why a run is to stop, as the fatal signal pending on a Linux task says
/// what ended it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FatalSignal {
    /// The run passed its deadline.
    Deadline,
    /// The run's frontend interrupted it.
    Interrupt,
}

/// The fatal signal pending on the calling thread's run, its deadline read
/// first; `None` while the run may go on waiting.
pub fn pending_fatal_signal() -> Option<FatalSignal> {
    let current = Current::get();
    let running = current.state();
    if running.deadline.is_some_and(|at| Instant::now() >= at) {
        Some(FatalSignal::Deadline)
    } else if running.task.interrupted.load(Ordering::SeqCst) {
        Some(FatalSignal::Interrupt)
    } else {
        None
    }
}

/// Whether the calling thread's run is to stop waiting, as Linux's
/// `fatal_signal_pending(current)` answers.
pub(crate) fn fatal_signal_pending() -> bool {
    pending_fatal_signal().is_some()
}

/// Whether a signal waits for the calling thread to handle it, as Linux's
/// `signal_pending(current)` answers.
pub(crate) fn signal_pending() -> bool {
    Task::current().signalled.load(Ordering::SeqCst)
}

/// Run `wait` as a wait any signal ends, as a Linux task sleeping in
/// `TASK_INTERRUPTIBLE`: a frontend whose thread cannot be told whether its
/// signal is fatal while it waits, as a Ruby Thread that gave the GVL up
/// cannot, has each wait of that thread end with `Errno::Restart`, takes the
/// signal where it called from, and calls again. Every other wait is killable.
pub fn interruptible<T>(wait: impl FnOnce() -> T) -> T {
    /// Puts the thread's wait state back however `wait` ends.
    struct Before(bool);

    impl Drop for Before {
        fn drop(&mut self) {
            INTERRUPTIBLE.set(self.0);
        }
    }

    let _before = Before(INTERRUPTIBLE.replace(true));
    wait()
}

/// Why the wait the calling thread is in is to end for the signal pending on
/// it, as Linux's `signal_pending_state` answers for the wait's state: a
/// killable wait ends with EINTR for a fatal signal alone, and an
/// interruptible one with ERESTARTSYS for any other.
pub(crate) fn signal_pending_state() -> Option<Errno> {
    if fatal_signal_pending() {
        Some(Errno::Interrupted)
    } else if signal_pending() && INTERRUPTIBLE.get() {
        Some(Errno::Restart)
    } else {
        None
    }
}

/// Take the signal pending on the calling thread's run, then answer the fatal
/// signal pending on it, as Linux's `exit_to_user_mode` does each time a task
/// goes back to running its own code. A frontend calls it where it tells its
/// own signal apart: an engine as its guest ticks or a call returns, and an
/// entry whose wait ended with `Errno::Restart` before it calls again.
pub fn exit_to_user_mode() -> Option<FatalSignal> {
    Task::current().signalled.store(false, Ordering::SeqCst);
    pending_fatal_signal()
}

/// Answer EINTR where the calling thread's run is to stop, as a long loop of
/// Linux's looks at `fatal_signal_pending` between its steps. A loop beneath a
/// sleeping lock calls it each step, so a deadline or an interrupt ends the
/// operation holding the lock.
pub fn stop_if_fatal() -> Result<(), Errno> {
    match pending_fatal_signal() {
        Some(_) => Err(Errno::Interrupted),
        None => Ok(()),
    }
}

/// When the calling thread's run is to stop, once it has a deadline.
pub(crate) fn deadline() -> Option<Instant> {
    Current::get().state().deadline
}

/// The most a wait sleeps before it looks again whether its run is to stop.
const MAX_SLEEP: Duration = Duration::from_millis(10);

/// How long a wait sleeps before it looks again whether its run is to stop:
/// never past its deadline.
pub(crate) fn sleep_slice() -> Duration {
    match deadline() {
        Some(at) => at.saturating_duration_since(Instant::now()).min(MAX_SLEEP),
        None => MAX_SLEEP,
    }
}

/// A process has one Blocking, so a test counts only the waits of the thread
/// that asked to.
#[cfg(test)]
pub(crate) mod testing {
    use std::cell::{Cell, RefCell};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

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

    /// Whether `holds` comes true within `MAX_WAIT`, looking as `wait_until`
    /// does, for a promise the test's own assertion states.
    pub(crate) fn holds_within_max_wait(mut holds: impl FnMut() -> bool) -> bool {
        let started = Instant::now();
        while !holds() {
            if started.elapsed() >= MAX_WAIT {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        true
    }

    /// What the thread `handle` runs answers, failing the test with `what` past
    /// `MAX_WAIT`, so a thread stuck on a lock fails rather than hangs.
    pub(crate) fn join<T>(what: &str, handle: std::thread::JoinHandle<T>) -> T {
        wait_until(what, || handle.is_finished());
        handle
            .join()
            .unwrap_or_else(|_| panic!("{what} must not panic"))
    }

    /// What the scoped thread `handle` runs answers, as `join` waits for one.
    pub(crate) fn join_scoped<T>(what: &str, handle: std::thread::ScopedJoinHandle<'_, T>) -> T {
        wait_until(what, || handle.is_finished());
        handle
            .join()
            .unwrap_or_else(|_| panic!("{what} must not panic"))
    }

    /// What `run` answers, each wait for a lock in it ending past `MAX_WAIT`, so a
    /// test thread waiting on a lock itself fails rather than hangs.
    pub(crate) fn within_max_wait<T>(run: impl FnOnce() -> T) -> T {
        run_task(Some(Instant::now() + MAX_WAIT), run)
    }

    /// What `run` answers as a run ending its waits at `deadline`, unrecorded,
    /// for a test that reads only the answer.
    pub(crate) fn run_task<T>(deadline: Option<Instant>, run: impl FnOnce() -> T) -> T {
        super::run_task(deadline, None, run).0
    }

    use super::{Blocking, BLOCKING};

    thread_local! {
        static COUNTS: RefCell<Option<Arc<AtomicUsize>>> = const { RefCell::new(None) };
        static SIGNALS: RefCell<Option<Arc<AtomicUsize>>> = const { RefCell::new(None) };
        static ON_SIGNAL: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
        static NAMED: RefCell<Option<super::Current>> = const { RefCell::new(None) };
        static WAITS_INTERRUPTIBLE: Cell<bool> = const { Cell::new(false) };
    }

    struct CountsWaits;

    impl Blocking for CountsWaits {
        fn wait(&self, wait: &mut dyn FnMut()) {
            COUNTS.with(|counts| {
                if let Some(counts) = counts.borrow().as_ref() {
                    counts.fetch_add(1, Ordering::SeqCst);
                }
            });
            if WAITS_INTERRUPTIBLE.get() {
                super::interruptible(wait);
            } else {
                wait();
            }
        }

        fn current(&self) -> Option<super::Current> {
            NAMED.with(|named| named.borrow().clone())
        }
    }

    /// What `run` answers while the registered `Blocking` names `task` as
    /// what this thread carries out.
    pub(crate) fn naming<T>(task: &super::Current, run: impl FnOnce() -> T) -> T {
        BLOCKING.get_or_init(|| Box::new(CountsWaits));
        NAMED.with(|named| *named.borrow_mut() = Some(task.clone()));
        let answer = run();
        NAMED.with(|named| *named.borrow_mut() = None);
        answer
    }

    /// What `run` answers while the registered `Blocking` makes each wait of
    /// this thread interruptible, as a frontend does for a thread of its own.
    pub(crate) fn waiting_interruptible<T>(run: impl FnOnce() -> T) -> T {
        BLOCKING.get_or_init(|| Box::new(CountsWaits));
        WAITS_INTERRUPTIBLE.set(true);
        let answer = run();
        WAITS_INTERRUPTIBLE.set(false);
        answer
    }

    /// Counts each wait this thread makes through the registered Blocking.
    pub(crate) fn count_waits() -> Arc<AtomicUsize> {
        BLOCKING.get_or_init(|| Box::new(CountsWaits));
        let counts = Arc::<AtomicUsize>::default();
        COUNTS.with(|held| *held.borrow_mut() = Some(counts.clone()));
        counts
    }

    /// Counts each time a wait of this thread wakes with a signal pending and
    /// sleeps on.
    pub(crate) fn count_signals() -> Arc<AtomicUsize> {
        let signals = Arc::<AtomicUsize>::default();
        SIGNALS.with(|held| *held.borrow_mut() = Some(signals.clone()));
        signals
    }

    /// Runs `stop` the next time a wait of this thread wakes with a signal
    /// pending and sleeps on, so a test holds a waiter there.
    pub(crate) fn on_signal(stop: impl FnOnce() + 'static) {
        ON_SIGNAL.with(|held| *held.borrow_mut() = Some(Box::new(stop)));
    }

    /// Where a wait of this thread woke with a signal pending that does not
    /// end it, holding no lock, before it sleeps on.
    pub(crate) fn woken_by_signal() {
        if !super::signal_pending() {
            return;
        }
        SIGNALS.with(|signals| {
            if let Some(signals) = signals.borrow().as_ref() {
                signals.fetch_add(1, Ordering::SeqCst);
            }
        });
        if let Some(stop) = ON_SIGNAL.with(|stop| stop.borrow_mut().take()) {
            stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // @behavior RT-403
    #[test]
    fn an_interrupt_around_a_run_stops_that_run_alone() {
        let (during_setup, after_teardown) = run_killable(|| {
            Task::current().interrupt();
            let during_setup = run_task(None, None, pending_fatal_signal).0;
            Task::current().interrupt();
            (during_setup, pending_fatal_signal())
        });
        let next = run_task(None, None, pending_fatal_signal).0;
        assert_eq!(
            (during_setup, after_teardown, next),
            (
                Some(FatalSignal::Interrupt),
                Some(FatalSignal::Interrupt),
                None
            ),
            "an interrupt while a run is set up must stop that run's waits, and \
             one while it is torn down must not stop the thread's next run"
        );
    }

    // @behavior RT-431
    #[test]
    fn a_frontends_answer_for_who_runs_stands_over_the_threads_own() {
        let named = Current::default();
        let carried = Current::default();
        let asked = testing::naming(&named, || carried.carry(current));
        assert_eq!(
            (asked, carried.carry(current)),
            (named.state().id, carried.state().id),
            "a lock asking who runs must read the task the registered Blocking names over \
             the one the thread carries, and the carried one once the Blocking names none"
        );
    }

    const NAP: Duration = Duration::from_millis(20);

    #[test]
    fn a_pause_counts_toward_the_run_it_is_in() {
        let (_, pauses) = run_task(None, None, || pause(|| std::thread::sleep(NAP)));
        assert!(
            pauses.total >= NAP,
            "a run that paused for {NAP:?} must report at least that, got {:?}",
            pauses.total
        );
    }

    #[test]
    fn a_pause_inside_a_pause_counts_once() {
        let started = Instant::now();
        let (_, pauses) = run_task(None, None, || pause(|| pause(|| std::thread::sleep(NAP))));
        assert!(
            pauses.total <= started.elapsed(),
            "nested pauses must count the outermost once, never more than the run took"
        );
    }

    #[test]
    fn a_resume_inside_a_pause_counts_as_running() {
        let started = Instant::now();
        let mut resumed = Duration::ZERO;
        let (_, pauses) = run_task(None, None, || {
            pause(|| {
                std::thread::sleep(NAP);
                // Timed inside the resume, so the span measured lies wholly
                // where the run is not paused.
                resume(|| {
                    let at = Instant::now();
                    std::thread::sleep(NAP);
                    resumed = at.elapsed();
                });
            })
        });
        let elapsed = started.elapsed();
        assert!(
            pauses.total >= NAP && pauses.total <= elapsed - resumed,
            "a run that resumed inside its pause must count only the paused part, \
             got {:?} of {elapsed:?} with {resumed:?} resumed",
            pauses.total
        );
    }

    #[test]
    fn a_wait_on_a_resource_counts_as_its_delay() {
        let (_, pauses) = run_task(None, None, || {
            schedule(Some(Resource::Lock), &mut || std::thread::sleep(NAP))
        });
        assert_eq!(
            pauses.delays.lock.count, 1,
            "one wait on a lock must count one lock delay"
        );
        assert!(
            pauses.delays.lock.total >= NAP.as_secs_f64() && pauses.total >= NAP,
            "a lock wait must count its time both as its delay and as the run's pause"
        );
    }

    #[test]
    fn a_wait_on_time_alone_is_a_pause_without_a_delay() {
        let (_, pauses) = run_task(None, None, || {
            schedule(None, &mut || std::thread::sleep(NAP))
        });
        assert_eq!(
            (pauses.delays, pauses.total >= NAP),
            (Delays::default(), true),
            "a wait on no resource, as a sleep, must pause the run and count no delay"
        );
    }

    #[test]
    fn a_run_within_another_writes_to_its_own_recorder_and_gives_the_outer_one_back() {
        let outer: Arc<dyn Recorder> = Arc::new(crate::TraceBuffer::new());
        let inner: Arc<dyn Recorder> = Arc::new(crate::TraceBuffer::new());
        let ((during, after), _) = run_task(None, Some(outer.clone()), || {
            let during = run_task(None, Some(inner.clone()), crate::trace::recorder).0;
            (during, crate::trace::recorder())
        });
        assert!(
            during.is_some_and(|r| Arc::ptr_eq(&r, &inner))
                && after.is_some_and(|r| Arc::ptr_eq(&r, &outer)),
            "a run within another must write to its own recorder, and the outer run to its own once it ends"
        );
        assert!(
            crate::trace::recorder().is_none(),
            "a thread outside any run must write to no recorder"
        );
    }

    #[test]
    fn a_run_within_another_counts_its_own_pauses() {
        let (inner, outer) = run_task(None, None, || {
            schedule(Some(Resource::Lock), &mut || {});
            run_task(None, None, || schedule(Some(Resource::Io), &mut || {})).1
        });
        assert_eq!(
            (outer.delays.lock.count, outer.delays.io.count),
            (1, 0),
            "the outer run must count only its own wait"
        );
        assert_eq!(
            (inner.delays.lock.count, inner.delays.io.count),
            (0, 1),
            "the run within it must count only its own wait"
        );
    }
}
