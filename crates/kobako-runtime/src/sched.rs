//! Who is running and how it waits, beneath every lock, as Linux's
//! `kernel/sched` is: a lock asks only for its wait to happen, so nothing
//! above it knows what waiting means to the frontend. A run past its deadline
//! or its cpu timeout, or one its frontend interrupted, stops waiting, as a
//! fatal signal ends Linux's killable waits, so one Sandbox holding a lock
//! never holds another's thread past that one's own end.

use std::cell::RefCell;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use crate::error::Trap;
use crate::snapshot::Delays;
use crate::trace::Recorder;
use crate::wait::Waiter;
use crate::Errno;

/// How one thread sleeps and is woken, as crossbeam's `Parker` and its
/// `Unparker` are one pair: whoever owns the thread says how it sleeps, as a
/// hypervisor answers a guest kernel's `pv_wait` and `pv_kick`.
pub trait ThreadParker: Send + Sync {
    /// Sleep the thread this was made on until `unpark` or `until`. An
    /// `unpark` that came first ends the next `park` at once, and a `park`
    /// may end early, so its caller looks again at what it waits for.
    fn park(&self, until: Option<Instant>);

    /// End the thread's `park`, from any thread.
    fn unpark(&self);
}

/// How a frontend's threads sleep, and which task each carries out. A frontend
/// whose threads share a lock of their own, as Ruby's threads share the GVL,
/// sleeps a thread the way that lock's owner has it sleep, so an owner that
/// needs the lock to finish gets it, as Linux's `schedule` let go of the big
/// kernel lock.
pub trait Parker: Send + Sync {
    /// What sleeps and wakes the calling thread, asked by the thread before
    /// it waits.
    fn thread(&self) -> Arc<dyn ThreadParker>;

    /// The task the calling thread carries out, where the frontend schedules
    /// its own tasks over threads, as a Ruby `Fiber`'s run is its own whatever
    /// thread the `Fiber` runs on. It is asked wherever the runtime asks who is
    /// running, and its answer stands over what the thread itself carries, as
    /// Linux's `current` is what the scheduler last set. `None` leaves the
    /// thread what it carries.
    fn current(&self) -> Option<Task> {
        None
    }

    /// Whether any signal ends a wait of the calling thread, as a Linux task
    /// sleeping in `TASK_INTERRUPTIBLE`: a thread that cannot be told whether
    /// its signal is fatal while it waits has each wait end with
    /// `Errno::Restart`, takes the signal where it called from, and calls
    /// again. Every other wait is killable.
    fn is_interruptible(&self) -> bool {
        false
    }
}

static PARKER: OnceLock<Box<dyn Parker>> = OnceLock::new();

/// Have every thread of this process sleep through `parker`, as a frontend
/// says once at startup; a later one is handed back, as
/// `register_filesystem` refuses a second. Without one a thread sleeps on a
/// parker of its own.
pub fn register_parker(parker: Box<dyn Parker>) -> Result<(), Box<dyn Parker>> {
    PARKER.set(parker)
}

/// A thread sleeping on a condition variable of its own, as a thread no
/// frontend schedules does.
#[derive(Default)]
struct OwnParker {
    unparked: Mutex<bool>,
    wake: Condvar,
}

impl ThreadParker for OwnParker {
    fn park(&self, until: Option<Instant>) {
        let mut unparked = self.unparked.lock().unwrap_or_else(PoisonError::into_inner);
        while !*unparked {
            unparked = match until {
                Some(at) => {
                    let wait = at.saturating_duration_since(Instant::now());
                    if wait.is_zero() {
                        break;
                    }
                    self.wake
                        .wait_timeout(unparked, wait)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
                None => self
                    .wake
                    .wait(unparked)
                    .unwrap_or_else(PoisonError::into_inner),
            };
        }
        *unparked = false;
    }

    fn unpark(&self) {
        *self.unparked.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.wake.notify_one();
    }
}

/// What one wait of a thread sleeps on where no frontend says how, for a
/// frontend to hand back for a thread it does not schedule. Each wait has
/// one of its own, so a wake meant for one never ends another's sleep, as
/// two `Fiber`s of one thread each waiting would otherwise share one.
pub fn own_parker() -> Arc<dyn ThreadParker> {
    Arc::<OwnParker>::default()
}

/// What sleeps and wakes the calling thread: its frontend's, or its own.
pub(crate) fn thread_parker() -> Arc<dyn ThreadParker> {
    match PARKER.get() {
        Some(parker) => parker.thread(),
        None => own_parker(),
    }
}

/// What a wait waits on, as Linux's delay accounting keeps one count for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Resource {
    /// A descriptor: a socket, an HTTP exchange, a lookup.
    Io,
    /// A lock another run holds.
    Lock,
}

/// Run `wait`, one wait of the calling thread from its first look to its
/// last, as Linux's `io_schedule` counts a sleep on I/O around `schedule`.
/// The run pauses where `wait` sleeps, through `sleep`, and what it paused on
/// `resource` counts as that resource's delay, `None` for one that waits on
/// time alone, as a sleep does.
pub(crate) fn wait_on<T>(resource: Option<Resource>, wait: impl FnOnce() -> T) -> T {
    let current = Task::current();
    let (paused_time_before, run_delay_before) = {
        let state = current.state();
        (state.paused_time(), state.run_delay)
    };
    let answer = wait();
    if let Some(resource) = resource {
        let mut state = current.state();
        let run_delay = state.run_delay.saturating_sub(run_delay_before);
        let paused_time = state.paused_time().saturating_sub(paused_time_before);
        state
            .pauses
            .delays
            .add(resource, paused_time.saturating_sub(run_delay));
    }
    answer
}

/// Run `f`, in which a wait of the calling thread sleeps, as a Linux task in
/// `schedule` accrues no CPU time. Each look around it runs the task's own
/// code, so a wait inside a pause leaves that pause as it found it.
pub(crate) fn sleep<T>(f: impl FnOnce() -> T) -> T {
    Task::current().pause(f)
}

/// Run `f`, in which the calling thread waits for its frontend to let it run
/// again, as a Linux task woken from a sleep waits on the run queue: Linux's
/// `sched_info` keeps that as `run_delay`, apart from what the task slept on.
/// A wait under way counts none of it as its resource's delay, so the
/// frontend counts it as its own.
pub fn wait_to_run<T>(f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let answer = f();
    let current = Task::current();
    let mut state = current.state();
    state.run_delay = state.run_delay.saturating_add(start.elapsed());
    answer
}

/// Run `f` as a stretch in which the calling thread's run is not running, as a
/// Linux task sleeping in `schedule` accrues no CPU time: a frontend wraps each
/// call it makes into code of its own, the host app's, with it. Pauses nest,
/// and the outermost one alone counts.
pub fn pause<T>(f: impl FnOnce() -> T) -> T {
    Task::current().pause(f)
}

/// Run `f` as a stretch in which the calling thread's run runs again inside a
/// pause, as a block a service yields to runs the guest.
pub(crate) fn resume<T>(f: impl FnOnce() -> T) -> T {
    /// Puts the pause back however `f` ends.
    struct ResumeGuard(Task, usize);

    impl Drop for ResumeGuard {
        fn drop(&mut self) {
            let mut state = self.0.state();
            state.pause_depth = self.1;
            if self.1 > 0 {
                state.paused_at = Some(Instant::now());
            }
        }
    }

    let current = Task::current();
    let pause_depth = {
        let mut state = current.state();
        state.end_pause();
        std::mem::take(&mut state.pause_depth)
    };
    let _paused = ResumeGuard(current, pause_depth);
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
    Task::current().state().id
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

/// What a thread carries out, as Linux's `task_struct`: who a lock knows as
/// its owner, when its run is to stop, and the signals pending on it. Every
/// thread carrying it shares one, so a run handed from thread to thread stays
/// one task, and its frontend signals it from any thread.
#[derive(Clone)]
pub struct Task(Arc<TaskInner>);

struct TaskInner {
    state: Mutex<State>,
    /// Whether a fatal signal is pending, as `SIGKILL` on a Linux task.
    interrupted: AtomicBool,
    /// Whether a signal that is not fatal is pending, as `TIF_SIGPENDING`.
    signalled: AtomicBool,
    /// The waiters its threads sleep on, each woken by a signal as
    /// `signal_wake_up` wakes a sleeping task.
    sleepers: Mutex<Vec<Arc<Waiter>>>,
}

struct State {
    id: TaskId,
    deadline: Option<Instant>,
    /// The cpu time the run may take, and when the run started.
    cpu_timeout: Option<(Instant, Duration)>,
    /// How many killable stretches the task is inside: a frontend's
    /// around its run, and a run within another where a Filesystem's own call
    /// starts another.
    syscall_depth: usize,
    /// How many runs the task carries out, one within another.
    runs: usize,
    recorder: Option<Arc<dyn Recorder>>,
    /// How many pauses the task is inside, and when the outermost began.
    pause_depth: usize,
    paused_at: Option<Instant>,
    pauses: Pauses,
    /// How long the task waited for its frontend to let it run again.
    run_delay: Duration,
}

impl State {
    fn new(id: TaskId) -> Self {
        Self {
            id,
            deadline: None,
            cpu_timeout: None,
            syscall_depth: 0,
            runs: 0,
            recorder: None,
            pause_depth: 0,
            paused_at: None,
            pauses: Pauses::default(),
            run_delay: Duration::ZERO,
        }
    }

    /// How long the task paused up to now, the pause under way included.
    fn paused_time(&self) -> Duration {
        let under_way = self.paused_at.map_or(Duration::ZERO, |at| at.elapsed());
        self.pauses.total.saturating_add(under_way)
    }

    /// Whether the run took its cpu timeout: the time since it started,
    /// less what it paused for.
    fn is_past_cpu_timeout(&self) -> bool {
        self.cpu_timeout.is_some_and(|(start, cpu_timeout)| {
            start.elapsed().saturating_sub(self.paused_time()) >= cpu_timeout
        })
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
    static CARRIED_TASK: RefCell<Option<Task>> = const { RefCell::new(None) };
    // The thread's own task, carried whenever it carries out no other.
    static OWN_TASK: Task = Task::default();
}

impl Default for Task {
    /// A task nobody carries out yet.
    fn default() -> Self {
        Self::new(TaskId::new())
    }
}

impl Task {
    fn new(id: TaskId) -> Self {
        Self(Arc::new(TaskInner {
            state: Mutex::new(State::new(id)),
            interrupted: AtomicBool::new(false),
            signalled: AtomicBool::new(false),
            sleepers: Mutex::default(),
        }))
    }

    /// A task nobody carries out yet that every lock knows as `owner`, as a
    /// run its frontend starts while `owner` cannot go on until it ends: it
    /// holds what `owner` holds and is refused what `owner` would wait on
    /// itself, while its deadline and signals stay its own.
    pub fn with_owner(owner: &Self) -> Self {
        Self::new(owner.state().id)
    }

    /// What the calling thread carries out, as Linux's `current`: the task
    /// its frontend names, the one it carries in another's place, or its own.
    pub fn current() -> Self {
        PARKER
            .get()
            .and_then(|parker| parker.current())
            .or_else(|| CARRIED_TASK.with(|slot| slot.borrow().clone()))
            .unwrap_or_else(|| OWN_TASK.with(Clone::clone))
    }

    /// Carry this task out on the calling thread while `f` runs, as a thread
    /// taking a run over from another, putting back what it carried before.
    pub fn carry<T>(&self, f: impl FnOnce() -> T) -> T {
        /// Puts back what the thread carried, however `f` ends.
        struct RestoreGuard(Option<Task>);

        impl Drop for RestoreGuard {
            fn drop(&mut self) {
                CARRIED_TASK.with(|slot| *slot.borrow_mut() = self.0.take());
            }
        }

        let _restore = RestoreGuard(CARRIED_TASK.with(|slot| slot.replace(Some(self.clone()))));
        f()
    }

    /// Have every wait of the run this task carries out stop, as a fatal
    /// signal ends a killable wait; it holds until that run ends. A frontend
    /// interrupts only a run its host gave up, which ends as that
    /// abandonment.
    pub fn interrupt(&self) {
        self.0.interrupted.store(true, Ordering::SeqCst);
        self.signal_wake_up();
    }

    /// Leave a signal that is not fatal pending on the task and wake the waits
    /// its threads sleep in: a killable wait sleeps on and an interruptible
    /// one ends. It holds until `exit_to_user_mode` takes it or the run ends.
    pub fn signal(&self) {
        self.0.signalled.store(true, Ordering::SeqCst);
        self.signal_wake_up();
    }

    /// Wake each waiter a thread of the task sleeps on, as Linux's
    /// `signal_wake_up` wakes a sleeping task for its pending signal.
    fn signal_wake_up(&self) {
        for waiter in self.sleepers().iter() {
            waiter.wake();
        }
    }

    fn sleepers(&self) -> MutexGuard<'_, Vec<Arc<Waiter>>> {
        self.0
            .sleepers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The `Recorder` this task's run writes to, as a task carries its perf
    /// context: the task holds it, and `trace` reads it.
    pub(crate) fn recorder(&self) -> Option<Arc<dyn Recorder>> {
        self.state().recorder.clone()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn pause<T>(&self, f: impl FnOnce() -> T) -> T {
        /// Ends the pause however `f` ends.
        struct PauseGuard<'a>(&'a Task);

        impl Drop for PauseGuard<'_> {
            fn drop(&mut self) {
                let mut state = self.0.state();
                state.pause_depth -= 1;
                if state.pause_depth == 0 {
                    state.end_pause();
                }
            }
        }

        {
            let mut state = self.state();
            if state.pause_depth == 0 {
                state.paused_at = Some(Instant::now());
            }
            state.pause_depth += 1;
        }
        let _pausing = PauseGuard(self);
        f()
    }
}

/// A waiter standing where a signal of its thread's task wakes it, until
/// dropped, as a Linux wait stands between `prepare_to_wait` and
/// `finish_wait`.
pub(crate) struct WaitEntry {
    task: Task,
    waiter: Arc<Waiter>,
}

impl Drop for WaitEntry {
    fn drop(&mut self) {
        self.task
            .sleepers()
            .retain(|waiter| !Arc::ptr_eq(waiter, &self.waiter));
    }
}

/// Have a signal of the calling thread's task wake `waiter` from here on, as
/// `prepare_to_wait` sets the task's state before the wait looks at what it
/// waits for, so a signal landing between the look and the sleep still ends
/// the sleep.
pub(crate) fn prepare_to_wait(waiter: &Arc<Waiter>) -> WaitEntry {
    let task = Task::current();
    task.sleepers().push(waiter.clone());
    WaitEntry {
        task,
        waiter: waiter.clone(),
    }
}

/// Run `run` as a run that stops waiting once `deadline` passes, it takes
/// `cpu_timeout` of cpu time, or its thread is interrupted, as a Linux task
/// stops a killable wait on a fatal signal, its tracepoints writing to
/// `recorder`. A run within another keeps the outer one's signals, and the
/// signals it takes end with it, so the outer one gets its own back. What
/// the run paused for comes back beside its answer.
pub fn run_task<T>(
    deadline: Option<Instant>,
    cpu_timeout: Option<Duration>,
    recorder: Option<Arc<dyn Recorder>>,
    run: impl FnOnce() -> T,
) -> (T, Pauses) {
    /// The run around this one, put back however `run` ends.
    struct OuterRun {
        current: Task,
        deadline: Option<Instant>,
        cpu_timeout: Option<(Instant, Duration)>,
        recorder: Option<Arc<dyn Recorder>>,
        pause_depth: usize,
        paused_at: Option<Instant>,
        pauses: Pauses,
        /// The signals pending on the run around this one, `interrupted` and
        /// `signalled`; the outermost run's hold until its frontend's call
        /// ends.
        signals: Option<(bool, bool)>,
    }

    impl OuterRun {
        /// Set `deadline`, `cpu_timeout`, and `recorder` for a run of
        /// `current`, keeping what the run around it had.
        fn enter(
            current: Task,
            deadline: Option<Instant>,
            cpu_timeout: Option<Duration>,
            recorder: Option<Arc<dyn Recorder>>,
        ) -> Self {
            let cpu_timeout = cpu_timeout.map(|cpu_timeout| (Instant::now(), cpu_timeout));
            let mut state = current.state();
            let outer = Self {
                current: current.clone(),
                deadline: std::mem::replace(&mut state.deadline, deadline),
                cpu_timeout: std::mem::replace(&mut state.cpu_timeout, cpu_timeout),
                recorder: std::mem::replace(&mut state.recorder, recorder),
                pause_depth: std::mem::take(&mut state.pause_depth),
                paused_at: state.paused_at.take(),
                pauses: std::mem::take(&mut state.pauses),
                signals: (state.runs > 0).then(|| {
                    (
                        current.0.interrupted.load(Ordering::SeqCst),
                        current.0.signalled.load(Ordering::SeqCst),
                    )
                }),
            };
            state.runs += 1;
            drop(state);
            outer
        }

        /// What the run this one wraps paused for.
        fn pauses(&self) -> Pauses {
            self.current.state().pauses
        }
    }

    impl Drop for OuterRun {
        fn drop(&mut self) {
            let mut state = self.current.state();
            state.deadline = self.deadline;
            state.cpu_timeout = self.cpu_timeout;
            state.recorder = self.recorder.take();
            state.pause_depth = self.pause_depth;
            state.paused_at = self.paused_at;
            state.pauses = self.pauses;
            state.runs -= 1;
            if let Some((interrupted, signalled)) = self.signals {
                self.current
                    .0
                    .interrupted
                    .store(interrupted, Ordering::SeqCst);
                self.current.0.signalled.store(signalled, Ordering::SeqCst);
            }
        }
    }

    run_syscall(|| {
        let outer = OuterRun::enter(Task::current(), deadline, cpu_timeout, recorder);
        let answer = run();
        (answer, outer.pauses())
    })
}

/// Run `call` as one call a frontend makes into the runtime, as Linux
/// brackets a system call between `syscall_enter_from_user_mode` and
/// `syscall_exit_to_user_mode`: a frontend brackets all it does for one call
/// around the run itself. A signal landing anywhere in it stays pending until
/// the outermost call returns, so it stops the waits of the run it was meant
/// for and never those of the thread's next.
pub fn run_syscall<T>(call: impl FnOnce() -> T) -> T {
    /// Lets the signals go once no call is left, however `call` ends.
    struct SyscallGuard(Task);

    impl Drop for SyscallGuard {
        fn drop(&mut self) {
            let mut state = self.0.state();
            state.syscall_depth -= 1;
            if state.syscall_depth == 0 {
                self.0 .0.interrupted.store(false, Ordering::SeqCst);
                self.0 .0.signalled.store(false, Ordering::SeqCst);
            }
        }
    }

    let current = Task::current();
    current.state().syscall_depth += 1;
    let _guard = SyscallGuard(current);
    call()
}

/// Why a run is to stop, as the fatal signal pending on a Linux task says
/// what ended it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FatalSignal {
    /// The run passed its deadline.
    Deadline,
    /// The run took its cpu timeout, as a Linux task past its hard
    /// `RLIMIT_CPU` is killed.
    CpuTimeout,
    /// The run's host gave it up: its frontend interrupted it, or a call the
    /// guest makes meets the abandonment first.
    Interrupt,
}

/// The trap ending a run the signal stops: the caps' own kinds, or the
/// host's.
impl From<FatalSignal> for Trap {
    fn from(signal: FatalSignal) -> Self {
        match signal {
            FatalSignal::Deadline => Trap::Timeout(signal.to_string()),
            FatalSignal::CpuTimeout => Trap::CpuTimeout(signal.to_string()),
            FatalSignal::Interrupt => Trap::Host(signal.to_string()),
        }
    }
}

/// Each message names no quantity, so one relayed to a script's author tells
/// nothing of the host.
impl fmt::Display for FatalSignal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            FatalSignal::Deadline => "wall-clock deadline exceeded",
            FatalSignal::CpuTimeout => "cpu timeout exceeded",
            FatalSignal::Interrupt => "the host abandoned the invocation",
        })
    }
}

/// The fatal signal pending on the calling thread's run, its deadline read
/// first and its cpu timeout next; `None` while the run may go on waiting.
pub fn fatal_signal() -> Option<FatalSignal> {
    let current = Task::current();
    let timed_out = {
        let state = current.state();
        if state.deadline.is_some_and(|at| Instant::now() >= at) {
            Some(FatalSignal::Deadline)
        } else if state.is_past_cpu_timeout() {
            Some(FatalSignal::CpuTimeout)
        } else {
            None
        }
    };
    if timed_out.is_some() {
        timed_out
    } else if current.0.interrupted.load(Ordering::SeqCst) {
        Some(FatalSignal::Interrupt)
    } else {
        None
    }
}

/// Whether the calling thread's run is to stop waiting, as Linux's
/// `fatal_signal_pending(current)` answers.
pub(crate) fn fatal_signal_pending() -> bool {
    fatal_signal().is_some()
}

/// Whether a signal waits for the calling thread to handle it, as Linux's
/// `signal_pending(current)` answers.
pub(crate) fn signal_pending() -> bool {
    Task::current().0.signalled.load(Ordering::SeqCst)
}

/// Whether any signal ends a wait of the calling thread, as its frontend says.
fn is_interruptible() -> bool {
    #[cfg(test)]
    if testing::waits_interruptible() {
        return true;
    }
    PARKER.get().is_some_and(|parker| parker.is_interruptible())
}

/// Why the wait the calling thread is in is to end for the signal pending on
/// it, as Linux's `signal_pending_state` answers for the wait's state: a
/// killable wait ends with EINTR for a fatal signal alone, and an
/// interruptible one with ERESTARTSYS for any other.
pub(crate) fn signal_pending_state() -> Option<Errno> {
    if fatal_signal_pending() {
        Some(Errno::Interrupted)
    } else if signal_pending() && is_interruptible() {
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
    Task::current().0.signalled.store(false, Ordering::SeqCst);
    fatal_signal()
}

/// Answer EINTR where the calling thread's run is to stop, as a long loop of
/// Linux's looks at `fatal_signal_pending` between its steps. A loop beneath a
/// sleeping lock calls it each step, so a deadline, a cpu timeout, or an
/// interrupt ends the operation holding the lock.
pub fn stop_if_fatal() -> Result<(), Errno> {
    match fatal_signal() {
        Some(_) => Err(Errno::Interrupted),
        None => Ok(()),
    }
}

/// When the calling thread's run is to stop, once it has a deadline.
pub(crate) fn deadline() -> Option<Instant> {
    Task::current().state().deadline
}

/// A process has one Parker, so a test counts only the sleeps of the thread
/// that asked to.
#[cfg(test)]
pub(crate) mod testing {
    use std::cell::{Cell, RefCell};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// The longest a test waits for another thread, so what never arrives fails
    /// the test instead of hanging the suite.
    pub(crate) const MAX_WAIT: Duration = Duration::from_secs(10);

    /// A place in the code a test holds its thread at, kept one per thread: a
    /// test hands it what to run, and the code runs that on reaching the
    /// place. A thread handed nothing passes straight through.
    pub(crate) struct PausePoint(RefCell<Option<Box<dyn FnMut()>>>);

    impl PausePoint {
        pub(crate) const fn new() -> Self {
            Self(RefCell::new(None))
        }

        /// Runs `pause` each time this thread reaches the place, from here on.
        pub(crate) fn each(&self, pause: impl FnMut() + 'static) {
            *self.0.borrow_mut() = Some(Box::new(pause));
        }

        /// Runs `stop` the next time this thread reaches the place, and never
        /// after.
        pub(crate) fn once(&self, stop: impl FnOnce() + 'static) {
            let mut stop = Some(stop);
            self.each(move || {
                if let Some(stop) = stop.take() {
                    stop();
                }
            });
        }

        /// The place itself. What runs is taken out meanwhile, so reaching
        /// the place again from inside it runs nothing.
        pub(crate) fn reach(&self) {
            let pause = self.0.borrow_mut().take();
            if let Some(mut pause) = pause {
                pause();
                self.0.borrow_mut().get_or_insert(pause);
            }
        }
    }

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

    /// Whether `task`'s run is inside a pause.
    pub(crate) fn is_paused(task: &super::Task) -> bool {
        task.state().pause_depth > 0
    }

    /// What `run` answers, each wait for a lock in it ending past `MAX_WAIT`, so a
    /// test thread waiting on a lock itself fails rather than hangs.
    pub(crate) fn within_max_wait<T>(run: impl FnOnce() -> T) -> T {
        run_task(Some(Instant::now() + MAX_WAIT), run)
    }

    /// What `run` answers as a run ending its waits at `deadline`, unrecorded,
    /// for a test that reads only the answer.
    pub(crate) fn run_task<T>(deadline: Option<Instant>, run: impl FnOnce() -> T) -> T {
        super::run_task(deadline, None, None, run).0
    }

    use super::{own_parker, Parker, ThreadParker, PARKER};

    thread_local! {
        static COUNTS: RefCell<Option<Arc<AtomicUsize>>> = const { RefCell::new(None) };
        static SIGNALS: RefCell<Option<Arc<AtomicUsize>>> = const { RefCell::new(None) };
        static ON_SIGNAL: PausePoint = const { PausePoint::new() };
        static NAMED: RefCell<Option<super::Task>> = const { RefCell::new(None) };
        static WAITS_INTERRUPTIBLE: Cell<bool> = const { Cell::new(false) };
    }

    /// A frontend that counts the waits of a test's thread that sleep, and
    /// names the task the thread carries out.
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

        fn current(&self) -> Option<super::Task> {
            NAMED.with(|named| named.borrow().clone())
        }
    }

    /// What `run` answers while the registered `Parker` names `task` as what
    /// this thread carries out.
    pub(crate) fn naming<T>(task: &super::Task, run: impl FnOnce() -> T) -> T {
        PARKER.get_or_init(|| Box::new(CountsWaits));
        NAMED.with(|named| *named.borrow_mut() = Some(task.clone()));
        let answer = run();
        NAMED.with(|named| *named.borrow_mut() = None);
        answer
    }

    /// Whether this thread's waits are interruptible for a test.
    pub(super) fn waits_interruptible() -> bool {
        WAITS_INTERRUPTIBLE.get()
    }

    /// What `run` answers while each wait of this thread is interruptible, as
    /// a frontend says for a thread of its own.
    pub(crate) fn waiting_interruptible<T>(run: impl FnOnce() -> T) -> T {
        WAITS_INTERRUPTIBLE.set(true);
        let answer = run();
        WAITS_INTERRUPTIBLE.set(false);
        answer
    }

    /// Counts each wait this thread makes from here on that sleeps through
    /// the registered `Parker`.
    pub(crate) fn count_waits() -> Arc<AtomicUsize> {
        PARKER.get_or_init(|| Box::new(CountsWaits));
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
        ON_SIGNAL.with(|point| point.once(stop));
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
        ON_SIGNAL.with(PausePoint::reach);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // @behavior RT-403
    #[test]
    fn an_interrupt_around_a_run_stops_that_run_alone() {
        let (during_setup, after_teardown) = run_syscall(|| {
            Task::current().interrupt();
            let during_setup = run_task(None, None, None, fatal_signal).0;
            Task::current().interrupt();
            (during_setup, fatal_signal())
        });
        let next = run_task(None, None, None, fatal_signal).0;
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

    // @behavior RT-438
    #[test]
    fn a_run_within_another_ends_the_signals_it_took_and_keeps_the_outer_ones() {
        let (inner_after, inner_kept) = run_task(None, None, None, || {
            run_task(None, None, None, || {
                Task::current().interrupt();
                Task::current().signal();
            });
            let inner_after = (fatal_signal(), signal_pending());
            Task::current().interrupt();
            let inner_kept = run_task(None, None, None, fatal_signal).0;
            (inner_after, inner_kept)
        })
        .0;
        assert_eq!(
            (inner_after, inner_kept),
            ((None, false), Some(FatalSignal::Interrupt)),
            "the signals a run within another takes must end with it, and the outer \
             run's interrupt must stop the run within it too"
        );
    }

    // @behavior RT-437
    #[test]
    fn a_run_past_its_cpu_timeout_is_to_stop_and_a_pause_spends_none_of_it() {
        // The run is placed a minute after its start, so no stall of the test
        // decides either answer: half a minute stands on each side.
        const SINCE_START: Duration = Duration::from_secs(60);
        let (ran, paused) = run_task(None, Some(SINCE_START / 2), None, || {
            let current = Task::current();
            if let Some((started, _)) = current.state().cpu_timeout.as_mut() {
                *started -= SINCE_START;
            }
            let ran = fatal_signal();
            current.state().pauses.total = SINCE_START;
            (ran, fatal_signal())
        })
        .0;
        assert_eq!(
            (ran, paused, stop_if_fatal()),
            (Some(FatalSignal::CpuTimeout), None, Ok(())),
            "a run a minute old under a cpu timeout of half a minute must be to stop, go on \
             where it paused for that whole minute, and leave the thread's next call running"
        );
    }

    // @behavior RT-431
    #[test]
    fn a_frontends_answer_for_who_runs_stands_over_the_threads_own() {
        let named = Task::default();
        let carried = Task::default();
        let asked = testing::naming(&named, || carried.carry(current));
        assert_eq!(
            (asked, carried.carry(current)),
            (named.state().id, carried.state().id),
            "a lock asking who runs must read the task the registered Parker names over \
             the one the thread carries, and the carried one once the Parker names none"
        );
    }

    const NAP: Duration = Duration::from_millis(20);

    #[test]
    fn a_pause_counts_toward_the_run_it_is_in() {
        let (_, pauses) = run_task(None, None, None, || pause(|| std::thread::sleep(NAP)));
        assert!(
            pauses.total >= NAP,
            "a run that paused for {NAP:?} must report at least that, got {:?}",
            pauses.total
        );
    }

    #[test]
    fn a_pause_inside_a_pause_counts_once() {
        let started = Instant::now();
        let (_, pauses) = run_task(None, None, None, || {
            pause(|| pause(|| std::thread::sleep(NAP)))
        });
        assert!(
            pauses.total <= started.elapsed(),
            "nested pauses must count the outermost once, never more than the run took"
        );
    }

    #[test]
    fn a_resume_inside_a_pause_counts_as_running() {
        let started = Instant::now();
        let mut resumed = Duration::ZERO;
        let (_, pauses) = run_task(None, None, None, || {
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
        let (_, pauses) = run_task(None, None, None, || {
            wait_on(Some(Resource::Lock), || sleep(|| std::thread::sleep(NAP)))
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
        let (_, pauses) = run_task(None, None, None, || {
            wait_on(None, || sleep(|| std::thread::sleep(NAP)))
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
        let ((during, after), _) = run_task(None, None, Some(outer.clone()), || {
            let during = run_task(None, None, Some(inner.clone()), crate::trace::recorder).0;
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
        let (inner, outer) = run_task(None, None, None, || {
            wait_on(Some(Resource::Lock), || {});
            run_task(None, None, None, || wait_on(Some(Resource::Io), || {})).1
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
