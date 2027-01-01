//! The runs in progress: which `Fiber` each is on, what it keeps, and what is
//! pending on it for the host app.
//!
//! A run leaves pending what a host app's callback raises that is not a
//! `StandardError`: `Interrupt`, `exit`, `throw`, `Timeout`, and any interrupt
//! delivered to the `Thread` while the run gives up the GVL. These belong to the
//! host, so none answers the guest: the invocation ends at its next host call,
//! and the run raises it again once control is back in Ruby.
//!
//! The runs are kept for the `Fiber` that started them, since a run's callbacks
//! come back on that `Fiber` whatever native thread it is on, and another
//! `Fiber`'s run on the same `Thread` is a run of its own. Each run, a nested one
//! included, has a pending slot of its own, so a run nested in a callback never
//! takes what is pending on the run around it. A nested invocation's end raises
//! what was pending in the outer callback, so it is pending on the outer run
//! next; a guest block a service yields to hands it back to that service the
//! same way. What is pending on a run belongs to it alone: one ending by a panic
//! drops it, and a `Fiber` outside any run has nothing pending, since no run
//! would raise it again.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use kobako_runtime::fork::{Loan, ProcessLocal};
use kobako_runtime::sched::Task;
use magnus::rb_sys::{AsRawId, AsRawValue, FromRawValue};
use magnus::value::{BoxValue, ReprValue};
use magnus::{Error as MagnusError, Integer, Object, RArray, Ruby, Thread, Value};

use super::errors;
use super::gvl;
use super::handoff::{self, GuestThread, Mailboxes, QueuedRun};
use super::park::{self, RunParker};

/// The runs in progress, each under the `Fiber` that started it, and the forks
/// holding new ones back. A forked child starts from none, as the process
/// made none of its own.
static RUNS: ProcessLocal<Runs> = ProcessLocal::new();

#[derive(Default)]
struct Runs {
    by_fiber: HashMap<FiberId, Arc<RunState>>,
    /// The guests of runs whose caller was collected, in progress until each
    /// ends.
    ending_mailboxes: Vec<Arc<Mailboxes>>,
    /// Each run queued for a guest thread, or handed one and not entered, with
    /// its caller.
    queued_runs: Vec<(CallerId, Arc<QueuedRun>)>,
    /// Who makes each fork under way, which found no run in progress: none for
    /// a frozen `Thread` or `Fiber`, which starts no run either.
    forking_callers: Vec<Option<CallerId>>,
    /// The outermost runs waiting for the forks under way to return, each with
    /// the runs a trap handler starts on its `Fiber` meanwhile.
    fork_waiters: HashMap<FiberId, Arc<RunState>>,
}

impl Runs {
    /// Whether a run is in progress, one whose caller was collected included
    /// until its guest ends.
    fn is_in_progress(&mut self) -> bool {
        self.ending_mailboxes
            .retain(|mailboxes| !mailboxes.has_ended());
        !self.by_fiber.is_empty() || !self.ending_mailboxes.is_empty()
    }

    /// Whether `thread` has a run yet to start: one queued, or one waiting for
    /// a fork under way. Its child would go on with that run, waiting for a
    /// thread or a fork that stayed behind.
    fn is_waiting_on(&self, thread: ThreadId) -> bool {
        self.queued_runs
            .iter()
            .any(|(caller, _)| caller.thread == thread)
            || self
                .fork_waiters
                .values()
                .any(|state| state.caller.thread == thread)
    }

    /// The run on `fiber`, in progress or waiting for a fork under way.
    fn on_fiber(&self, fiber: FiberId) -> Option<&Arc<RunState>> {
        self.by_fiber
            .get(&fiber)
            .or_else(|| self.fork_waiters.get(&fiber))
    }

    /// A run on `thread`, in progress or waiting for a fork under way.
    fn on_thread(&self, thread: ThreadId) -> Option<&Arc<RunState>> {
        self.by_fiber
            .values()
            .chain(self.fork_waiters.values())
            .find(|state| state.caller.thread == thread)
    }

    /// Who started each outermost run: in progress, waiting for a fork under
    /// way, or queued.
    fn callers(&self) -> impl Iterator<Item = CallerId> {
        self.by_fiber
            .values()
            .chain(self.fork_waiters.values())
            .map(|state| state.caller)
            .chain(self.queued_runs.iter().map(|&(caller, _)| caller))
    }

    /// Let the runs waiting for a fork in once no fork is under way, answering
    /// them for their callers to be woken.
    fn let_fork_waiters_in(&mut self) -> Vec<Arc<RunState>> {
        if !self.forking_callers.is_empty() {
            return Vec::new();
        }
        let fork_waiters = std::mem::take(&mut self.fork_waiters);
        let states = fork_waiters.values().cloned().collect();
        self.by_fiber.extend(fork_waiters);
        states
    }
}

/// Counts a run among those queued for a guest thread until it drops, so its
/// `Thread` is refused a fork and a run a trap handler starts on it finds it.
/// A run queued on another `Thread` refuses neither. The run gives its place
/// in the queue up with it, or the thread handed to it.
pub(super) struct QueuedRunGuard(Loan<Arc<QueuedRun>>);

impl QueuedRunGuard {
    /// Counts `run`, which `caller` has queued.
    pub(super) fn new(caller: CallerId, run: Arc<QueuedRun>) -> Self {
        with_runs(|runs| runs.queued_runs.push((caller, run.clone())));
        Self(Loan::new(run))
    }
}

impl Drop for QueuedRunGuard {
    /// A forked child gives no place up, as the run waited in its parent's
    /// queue, whose locks a guest's thread left behind may hold.
    fn drop(&mut self) {
        if let Some(run) = self.0.take_back() {
            with_runs(|runs| {
                runs.queued_runs
                    .retain(|(_, other)| !Arc::ptr_eq(other, &run))
            });
            run.leave();
        }
    }
}

/// Run `f` on the runs in progress.
fn with_runs<R>(f: impl FnOnce(&mut Runs) -> R) -> R {
    RUNS.with(|runs| f(runs.get_or_insert_with(Runs::default)))
}

/// Hold new runs back for a fork, unless a run is in progress, which a forked
/// child would inherit the locks of, or waits to start on the calling `Thread`.
/// Checking and holding back are one step, so no run starts between them.
pub(super) fn hold_runs_back(ruby: &Ruby) -> bool {
    let caller = CallerId::current(ruby).ok();
    with_runs(|runs| {
        let held = !runs.is_in_progress()
            && !caller.is_some_and(|caller| runs.is_waiting_on(caller.thread));
        if held {
            runs.forking_callers.push(caller);
        }
        held
    })
}

/// Let runs in again as a fork that held them back returns. The last one
/// enters every waiting run in the same step, so no fork closes the gate
/// before they do, and then wakes their callers. A forked child held none back.
pub(super) fn let_runs_in(ruby: &Ruby) {
    let fiber = CallerId::current(ruby).ok().map(|caller| caller.fiber);
    let states: Vec<_> = with_runs(|runs| {
        let forking_callers = &mut runs.forking_callers;
        if let Some(at) = forking_callers
            .iter()
            .position(|caller| caller.map(|caller| caller.fiber) == fiber)
        {
            forking_callers.swap_remove(at);
        }
        runs.let_fork_waiters_in()
    });
    wake(states);
}

/// Wake the callers of the runs in `states`, which waited for a fork.
fn wake(states: Vec<Arc<RunState>>) {
    for state in states {
        let activations = lock(&state.activations).clone();
        for activation in activations {
            activation.parker.unpark();
        }
    }
}

/// One outermost run on a `Fiber` and the runs nested in its callbacks.
pub(super) struct RunState {
    /// The task every thread carrying the outermost run out shares, so a
    /// lock its guest holds knows a nested run's guest, or a guest of a run
    /// another `Fiber` of the `Thread` starts meanwhile, as the same owner.
    owner: Task,
    /// Each run in progress, the outermost's first.
    activations: Mutex<Vec<Arc<Activation>>>,
    /// The Ruby objects the run's guests reach, one entry for each pin. The
    /// run's caller marks them, so the collector keeps them where they stand
    /// while the caller does, and frees them with a caller that never came back.
    pins: Mutex<Vec<rb_sys::VALUE>>,
    /// Who started the outermost run.
    caller: CallerId,
}

/// One run in progress on a `Fiber`, nested or outermost, with what it holds
/// for the host. Each run holds its own, so a run nested in a callback,
/// whenever it starts, neither sees nor takes what the run around it holds,
/// as wasmtime gives each entry into Wasm its own `CallThreadState`.
struct Activation {
    /// The run's task. A nested run carries one of its own with the
    /// outermost's owner, so the signals its caller sends it end with it, as
    /// `Task::with_owner` keeps them.
    task: Task,
    pending_error: PendingErrorSlot,
    /// Whether `pending_error` holds an error, read by the guest's own thread.
    pending: Arc<AtomicBool>,
    /// How many errors `pending_error` was left with, so a callback knows
    /// whether it left one.
    errors_left: AtomicUsize,
    /// What a guest block of the run handed its service as it ended the run.
    ended_by: PendingErrorSlot,
    /// The guest thread the run took, until its guest starts.
    guest: Mutex<Option<GuestThread>>,
    /// The mailboxes the run shares with its guest, once its caller serves it.
    mailboxes: OnceLock<Arc<Mailboxes>>,
    /// What the run's caller sleeps on, until the run ends.
    parker: Arc<RunParker>,
}

impl Activation {
    fn new(task: Task, guest: GuestThread, parker: Arc<RunParker>) -> Self {
        Self {
            task,
            guest: Mutex::new(Some(guest)),
            parker,
            pending_error: PendingErrorSlot::default(),
            pending: Arc::default(),
            errors_left: AtomicUsize::new(0),
            ended_by: PendingErrorSlot::default(),
            mailboxes: OnceLock::new(),
        }
    }

    /// The mailboxes the run shares with its guest while that guest lasts.
    fn guest_mailboxes(&self) -> Option<&Arc<Mailboxes>> {
        self.mailboxes
            .get()
            .filter(|mailboxes| !mailboxes.has_ended())
    }

    /// Take back what the run holds.
    fn take(&self) -> Option<PendingError> {
        let pending_error = self.pending_error.take();
        self.pending.store(false, Ordering::SeqCst);
        pending_error
    }
}

impl RunState {
    /// End the run of `activation` once, handing back what it held, and giving
    /// a guest thread it started nothing on to the next run. Its `Fiber` is out
    /// of a run with the last one to end there.
    fn end(self: &Arc<Self>, activation: &Arc<Activation>) -> Option<PendingError> {
        activation.parker.leave();
        let guest = lock(&activation.guest).take();
        drop(guest);
        let is_last = {
            let mut activations = lock(&self.activations);
            activations.retain(|other| !Arc::ptr_eq(other, activation));
            activations.is_empty()
        };
        if is_last {
            let fiber = self.caller.fiber;
            with_runs(|runs| {
                for registry in [&mut runs.by_fiber, &mut runs.fork_waiters] {
                    if registry
                        .get(&fiber)
                        .is_some_and(|state| Arc::ptr_eq(state, self))
                    {
                        registry.remove(&fiber);
                    }
                }
            });
        }
        drop(activation.ended_by.take());
        activation.take()
    }

    /// End the run of `activation` as its caller never comes back: a guest
    /// that started goes on without its caller, every wait of it interrupted,
    /// and is in progress until it ends.
    fn reap(self: &Arc<Self>, activation: &Arc<Activation>) {
        if let Some(mailboxes) = activation.guest_mailboxes() {
            mailboxes.orphan();
            with_runs(|runs| runs.ending_mailboxes.push(mailboxes.clone()));
        }
        self.end(activation);
    }

    /// The innermost run in progress.
    fn innermost_activation(&self) -> Option<Arc<Activation>> {
        lock(&self.activations).last().cloned()
    }

    /// Keep `value` for the run.
    pub(super) fn pin(&self, value: rb_sys::VALUE) {
        lock(&self.pins).push(value);
    }

    /// Let go of one pin of `value`.
    pub(super) fn unpin(&self, value: rb_sys::VALUE) {
        let mut pins = lock(&self.pins);
        if let Some(at) = pins.iter().position(|&pin| pin == value) {
            pins.swap_remove(at);
        }
    }

    /// The Ruby objects the run keeps, for its caller to mark.
    pub(super) fn pins(&self) -> Vec<rb_sys::VALUE> {
        lock(&self.pins).clone()
    }

    /// The task of the innermost run in progress.
    pub(super) fn task(&self) -> Task {
        self.innermost_activation()
            .map_or_else(|| self.owner.clone(), |activation| activation.task.clone())
    }
}

/// One invocation or compile on this `Fiber`, which raises what it held once
/// it is back in Ruby.
pub(super) struct Run {
    fiber: FiberId,
    state: Arc<RunState>,
    activation: Arc<Activation>,
}

impl Run {
    /// A run on the `Fiber` of `caller`: a nested one shares the run its `Fiber`
    /// is in, or waits to enter as a trap handler starts one there, and an
    /// outermost one starts a run of its own. Locks know an outermost one as
    /// the run another `Fiber` of the `Thread` has, as CRuby refuses a Mutex
    /// another `Fiber` of the `Thread` owns, unless `scheduler_waits` says a
    /// `Fiber` scheduler takes the run's waits, as CRuby leaves a Mutex wait to
    /// the scheduler.
    ///
    /// An outermost run is in progress at once, or waits while a fork is
    /// under way, which `wait_for_forks` sees to. Its guest starts on `guest`,
    /// and its caller sleeps on `parker`.
    pub(super) fn new(
        caller: CallerId,
        scheduler_waits: bool,
        guest: GuestThread,
        parker: Arc<RunParker>,
    ) -> Self {
        let fiber = caller.fiber;
        let outer = with_runs(|runs| runs.on_fiber(fiber).cloned());
        let is_nested = outer.is_some();
        let state = outer.unwrap_or_else(|| start(caller, scheduler_waits));
        let task = if is_nested {
            Task::with_owner(&state.owner)
        } else {
            state.owner.clone()
        };
        let activation = Arc::new(Activation::new(task, guest, parker));
        lock(&state.activations).push(activation.clone());
        if !is_nested {
            with_runs(|runs| {
                let runs_by_fiber = if runs.forking_callers.is_empty() {
                    &mut runs.by_fiber
                } else {
                    &mut runs.fork_waiters
                };
                runs_by_fiber.insert(fiber, state.clone());
            });
        }
        Self {
            fiber,
            state,
            activation,
        }
    }

    /// Whether the run waits for a fork under way to return.
    pub(super) fn waits_for_forks(&self) -> bool {
        with_runs(|runs| runs.fork_waiters.contains_key(&self.fiber))
    }

    /// Wait, without the GVL, until the last fork under way enters the run. An
    /// interrupt ends the wait, and the run gives back its place as it ends,
    /// whether still waiting or entered as the interrupt came. A run a trap
    /// handler starts meanwhile enters with this one and ends first, so this
    /// one is still in progress once the handler returns. A fork whose `Thread`
    /// ended never returns, so it is let go first, and one left on the exiting
    /// main `Thread` refuses the run.
    pub(super) fn wait_for_forks(&self, ruby: &Ruby) -> Result<(), MagnusError> {
        if self.waits_for_forks() {
            reap_orphans(ruby)?;
        }
        while self.waits_for_forks() {
            let look = next_look(ruby)?;
            if look.is_some() && is_forking(main_thread(ruby)?) {
                return Err(errors::trap_err(
                    ruby,
                    "a run cannot wait for a fork as the process exits",
                ));
            }
            self.activation.parker.wait(look)?;
            gvl::keep_pending_jump(|| ruby.thread_check_ints())?;
        }
        Ok(())
    }

    /// What the run's caller sleeps on.
    pub(super) fn parker(&self) -> Arc<RunParker> {
        self.activation.parker.clone()
    }

    /// The guest thread the run took, for its caller to start its guest on.
    pub(super) fn take_guest(&self) -> GuestThread {
        lock(&self.activation.guest)
            .take()
            .expect("a run starts its guest once")
    }

    pub(super) fn state(&self) -> &RunState {
        &self.state
    }

    /// The task this run's guest carries.
    pub(super) fn task(&self) -> Task {
        self.activation.task.clone()
    }

    /// Whether this run holds an error, as its guest's thread asks it.
    pub(super) fn pending_flag(&self) -> Arc<AtomicBool> {
        self.activation.pending.clone()
    }

    /// Keep the `mailboxes` this run shares with its guest, so a guest block
    /// its callbacks call finds the guest it belongs to. A run serves one
    /// guest, so they are set once.
    pub(super) fn set_mailboxes(&self, mailboxes: Arc<Mailboxes>) {
        let _ = self.activation.mailboxes.set(mailboxes);
    }

    /// End this run once, handing back what it held for its caller to raise.
    pub(super) fn end(&self) -> Option<PendingError> {
        self.state.end(&self.activation)
    }
}

impl Drop for Run {
    /// The collector freed the run's caller, its `Fiber` suspended in it.
    fn drop(&mut self) {
        self.state.reap(&self.activation);
    }
}

/// Whether a fork is under way, which a run that starts now waits for.
pub(super) fn is_fork_under_way() -> bool {
    with_runs(|runs| !runs.forking_callers.is_empty())
}

/// Whether a fork `thread` makes is under way.
fn is_forking(thread: Thread) -> bool {
    let thread = number_of(thread.as_raw());
    with_runs(|runs| {
        let mut forking_callers = runs.forking_callers.iter().flatten();
        forking_callers.any(|caller| Some(caller.thread.0) == thread)
    })
}

/// End each run and fork whose `Thread` ended with its `Fiber` suspended in
/// it, a run still queued for a guest thread or waiting for a fork included.
/// Ruby resumes no `Fiber` on another `Thread`, so its caller never comes
/// back, and what it holds need not wait for the collector.
///
/// The main `Thread` is living whatever Ruby lists: as a process exits, Ruby
/// counts it ended first and runs the finalizers left on it last, and one may
/// resume its `Fiber`s.
pub(super) fn reap_orphans(ruby: &Ruby) -> Result<(), MagnusError> {
    let threads: RArray = ruby.class_thread().funcall("list", ())?;
    let living_threads: HashSet<u64> = threads
        .into_iter()
        .chain([main_thread(ruby)?.as_value()])
        .filter_map(|thread| number_of(thread.as_raw()))
        .collect();
    let has_ended = |caller: CallerId| !living_threads.contains(&caller.thread.0);
    let (left, queued_runs, states) = with_runs(|runs| {
        let left: Vec<_> = runs
            .by_fiber
            .values()
            .chain(runs.fork_waiters.values())
            .filter(|state| has_ended(state.caller))
            .cloned()
            .collect();
        let queued_runs: Vec<_> = runs
            .queued_runs
            .extract_if(.., |(caller, _)| has_ended(*caller))
            .collect();
        runs.forking_callers
            .retain(|caller| !caller.is_some_and(has_ended));
        (left, queued_runs, runs.let_fork_waiters_in())
    });
    for state in left {
        let activations = lock(&state.activations).clone();
        for activation in activations {
            state.reap(&activation);
        }
    }
    for (_, run) in queued_runs {
        run.leave();
    }
    wake(states);
    Ok(())
}

/// The process's main `Thread`.
fn main_thread(ruby: &Ruby) -> Result<Thread, MagnusError> {
    ruby.class_thread().funcall("main", ())
}

/// Whether the process is exiting: Ruby counts the main `Thread` ended while it
/// waits for the others. The main one's `Fiber`s then go on only from a
/// finalizer, past every other `Thread`'s end, so nothing may wait for them.
fn is_exiting(ruby: &Ruby) -> Result<bool, MagnusError> {
    let is_alive: bool = main_thread(ruby)?.funcall("alive?", ())?;
    Ok(!is_alive)
}

/// How long a run waits as the process exits before it looks again for what a
/// `Thread` that ended left behind, as CRuby's `rb_thread_terminate_all` looks
/// again for the `Thread`s it waits for.
const EXIT_LOOK: Duration = Duration::from_secs(1);

/// When a run about to wait is to look again: never before the process is
/// exiting, as another run or Ruby's collector ends the runs of a `Thread` that
/// ended by then. Neither may come while the process exits, so the wait ends
/// them itself.
fn next_look(ruby: &Ruby) -> Result<Option<Instant>, MagnusError> {
    if !is_exiting(ruby)? {
        return Ok(None);
    }
    reap_orphans(ruby)?;
    Ok(Some(Instant::now() + EXIT_LOOK))
}

/// When a run queued for a guest thread is to look again, as `next_look` says.
/// It raises where the exiting main `Thread` keeps every guest thread, or is
/// handed the next ones, as waiting for one would keep the process from exiting.
pub(super) fn next_look_for_guest(ruby: &Ruby) -> Result<Option<Instant>, MagnusError> {
    let look = next_look(ruby)?;
    if look.is_some() && guest_threads_kept_by(main_thread(ruby)?) >= GuestThread::max() {
        return Err(errors::trap_err(
            ruby,
            "no guest thread is free as the process exits",
        ));
    }
    Ok(look)
}

/// How many guest threads the runs of `thread` keep, counting one for each run
/// queued, which is handed the next.
fn guest_threads_kept_by(thread: Thread) -> usize {
    let Some(thread) = number_of(thread.as_raw()).map(ThreadId) else {
        return 0;
    };
    let (states, queued_count) = with_runs(|runs| {
        let states: Vec<_> = runs
            .by_fiber
            .values()
            .chain(runs.fork_waiters.values())
            .filter(|state| state.caller.thread == thread)
            .cloned()
            .collect();
        let queued_count = runs
            .queued_runs
            .iter()
            .filter(|(caller, _)| caller.thread == thread)
            .count();
        (states, queued_count)
    });
    // A guest block enters its run again, which takes no thread more.
    let activations: HashSet<_> = states
        .iter()
        .flat_map(|state| lock(&state.activations).clone())
        .map(|activation| Arc::as_ptr(&activation))
        .collect();
    activations.len() + queued_count
}

/// Start an outermost run of `caller`'s. Unless a `Fiber` scheduler takes its
/// waits, locks know it as a run another `Fiber` of the `Thread` has: no such
/// run goes on while this `Thread` waits.
fn start(caller: CallerId, scheduler_waits: bool) -> Arc<RunState> {
    let owner = (!scheduler_waits)
        .then(|| with_runs(|runs| runs.on_thread(caller.thread).cloned()))
        .flatten()
        .map_or_else(Task::default, |run| Task::with_owner(&run.owner));
    Arc::new(RunState {
        owner,
        activations: Mutex::default(),
        pins: Mutex::default(),
        caller,
    })
}

/// Whether a run `caller` starts now starts under another: nested in a
/// callback of its own run, in a trap handler as that run waits for a fork or
/// a guest thread, or beside a run another `Fiber` of the `Thread` has while no
/// `Fiber` scheduler takes this one's wait for a guest thread. That run holds a
/// guest thread, or is handed the next one, and goes on only once this one
/// returns.
pub(super) fn starts_under_another(caller: CallerId) -> bool {
    with_runs(|runs| runs.callers().any(|other| caller.blocks(other)))
}

/// A `Fiber` as a run knows it: a number the `Fiber` keeps from its first run on
/// and no other is given. Its address goes to another `Fiber` once it is
/// collected, which may come before its run is freed.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct FiberId(u64);

/// A `Thread` as a run knows it, numbered as a `Fiber` is.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ThreadId(u64);

/// Who starts a run: the calling `Fiber`, and the `Thread` it is on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct CallerId {
    fiber: FiberId,
    thread: ThreadId,
    /// Whether a `Fiber` scheduler takes the caller's waits for a guest thread
    /// and for a fork, whether its run gives the GVL up or not.
    scheduled: bool,
}

impl CallerId {
    /// The calling `Fiber` and its `Thread`, each numbered by its first run. A
    /// frozen one takes no number, and raises `FrozenError`.
    pub(super) fn current(ruby: &Ruby) -> Result<Self, MagnusError> {
        Ok(Self {
            fiber: FiberId(assign_number(ruby.fiber_current())?),
            thread: ThreadId(assign_number(ruby.thread_current())?),
            scheduled: park::scheduler_takes_waits(),
        })
    }

    /// Whether a `Fiber` scheduler takes the caller's waits for a guest thread
    /// and for a fork.
    pub(super) fn is_scheduled(self) -> bool {
        self.scheduled
    }

    /// Whether a run `self` starts would keep `other` from going on until it
    /// returns: both are one `Fiber`, or `Fiber`s of one `Thread` where no
    /// `Fiber` scheduler takes the run's waits.
    fn blocks(self, other: Self) -> bool {
        self.fiber == other.fiber || (!self.scheduled && self.thread == other.thread)
    }
}

/// The calling `Fiber`, asked while holding the GVL, or `None` for one that
/// never started a run. Most callers ask from inside a wait or a callback with
/// no `Ruby` at hand, and getting one checks the thread on every call, so the
/// `Fiber` is read from CRuby itself.
pub(crate) fn fiber_id() -> Option<FiberId> {
    // SAFETY: `rb_fiber_current` reads the calling thread's own execution
    // context, which a thread holding the GVL may.
    number_of(unsafe { rb_sys::rb_fiber_current() }).map(FiberId)
}

/// Give `object` the next number unless it keeps one, answering the one it
/// keeps from then on.
fn assign_number(object: impl Object + AsRawValue) -> Result<u64, MagnusError> {
    static NEXT: AtomicU64 = AtomicU64::new(0);

    if let Some(number) = number_of(object.as_raw()) {
        return Ok(number);
    }
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    object.ivar_set(NUMBER_IVAR, number)?;
    Ok(number)
}

/// The number `object` keeps, or `None` where no run numbered it.
fn number_of(object: rb_sys::VALUE) -> Option<u64> {
    static ID: OnceLock<rb_sys::ID> = OnceLock::new();

    let id = *ID.get_or_init(|| {
        Ruby::get()
            .expect("a Thread that was not given up holds the GVL")
            .intern(NUMBER_IVAR)
            .as_raw()
    });
    // SAFETY: `object` is the calling `Fiber` or a live `Thread`, and reading an
    // instance variable neither allocates nor raises.
    let number = unsafe { Value::from_raw(rb_sys::rb_ivar_get(object, id)) };
    Integer::from_value(number).and_then(|number| number.to_u64().ok())
}

/// The name a `Fiber` and a `Thread` keep their number under, hidden from Ruby
/// as it is no instance variable's name.
const NUMBER_IVAR: &str = "kobako_number";

/// Refuse a run the calling `Fiber` starts while its own run's guest runs, as
/// what Ruby runs between two callbacks starts one: a trap handler or a
/// finalizer. The run it would share has a guest going on beside it, so it
/// nests in nothing, as CRuby refuses a Mutex in a trap handler.
pub(super) fn refuse_beside_guest(ruby: &Ruby) -> Result<(), MagnusError> {
    let beside = innermost_activation().is_some_and(|activation| {
        activation
            .guest_mailboxes()
            .is_some_and(|mailboxes| !mailboxes.is_answering())
    });
    if beside {
        Err(errors::trap_err(
            ruby,
            "a run cannot start while its Fiber's run is running its guest",
        ))
    } else {
        Ok(())
    }
}

/// Refuse a run `caller` starts inside its own fork, as a trap handler, a
/// finalizer, or a `_fork` hook on the forking `Thread` does. The run would
/// wait for that fork, which goes on only once the run returns. Another
/// `Fiber` of the `Thread` waits where a `Fiber` scheduler takes the wait.
pub(super) fn refuse_inside_fork(ruby: &Ruby, caller: CallerId) -> Result<(), MagnusError> {
    let inside = with_runs(|runs| {
        let mut forking_callers = runs.forking_callers.iter().flatten();
        forking_callers.any(|&other| caller.blocks(other))
    });
    if inside {
        Err(errors::trap_err(
            ruby,
            "a run cannot start on a Thread whose fork is under way",
        ))
    } else {
        Ok(())
    }
}

/// The run the calling `Fiber` is in, asked while holding the GVL.
pub(super) fn current_run() -> Option<Arc<RunState>> {
    let fiber = fiber_id()?;
    with_runs(|runs| runs.by_fiber.get(&fiber).cloned())
}

/// The innermost run the calling `Fiber` has in progress.
fn innermost_activation() -> Option<Arc<Activation>> {
    current_run().and_then(|state| state.innermost_activation())
}

/// The run a guest block belongs to: the mailboxes it shares with its guest,
/// and what the run holds for the host.
pub(super) struct BlockRun(Arc<Activation>);

impl BlockRun {
    /// The run of the guest the calling `Fiber` serves now, for a guest block
    /// its service is handed.
    pub(super) fn current() -> Self {
        Self(
            innermost_activation().expect("a Service is dispatched while its run serves the guest"),
        )
    }

    /// Run `f` on the mailboxes of the block's guest, with its run innermost
    /// again whichever run's service calls the block, so what Ruby raises
    /// meanwhile is held by the run whose guest runs.
    pub(super) fn reenter<R>(&self, f: impl FnOnce(&Mailboxes) -> R) -> R {
        /// Lets the block's run go however `f` ends.
        struct Reentry<'a>(&'a RunState);

        impl Drop for Reentry<'_> {
            fn drop(&mut self) {
                lock(&self.0.activations).pop();
            }
        }

        let mailboxes = self
            .0
            .mailboxes
            .get()
            .expect("a guest block's run serves its guest");
        let state = current_run().expect("a guest block re-enters inside its run");
        lock(&state.activations).push(self.0.clone());
        let _reentry = Reentry(&state);
        f(mailboxes)
    }

    /// End the block's run where it holds something, handing that back, so the
    /// service that called the block raises it and its own run holds it next,
    /// as a nested invocation's end does. The guest goes no further, whatever
    /// the service does with it.
    pub(super) fn end(&self) -> Option<PendingError> {
        let pending_error = self.0.take()?;
        self.0.ended_by.replace(pending_error.error().clone());
        self.0.task.interrupt();
        Some(pending_error)
    }

    /// The exception that ended the block's run, for the block to raise where a
    /// service calls it again, so an `ensure` doing so does not lose it. `None`
    /// for a `throw` or a `Thread`'s end, as Ruby starts neither a second time.
    pub(super) fn ended_by(&self) -> Option<MagnusError> {
        self.0
            .ended_by
            .error()
            .filter(|error| error.value().is_some())
    }
}

/// A copy of what the innermost run holds for the host, leaving it held.
/// Reading the copy may call Ruby, which may start a run of its own, so it is
/// read with none of the run's own state taken.
pub(super) fn held_error() -> Option<MagnusError> {
    innermost_activation().and_then(|activation| activation.pending_error.error())
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An error held until control is back in Ruby, as CRuby keeps a `Thread`'s
/// pending interrupt until it may raise there. Its exception, when it carries
/// one, is kept rooted while the guest finishes unwinding.
pub(crate) struct PendingError {
    error: MagnusError,
    _exception: Option<BoxValue<Value>>,
}

/// What a run, or a `Thread` outside any run, holds for the host to raise:
/// the last error left, until it is taken, as one raised in a Ruby `ensure`
/// replaces the one it was run for. Its lock is taken holding the GVL, and
/// takes nothing while held.
#[derive(Default)]
pub(crate) struct PendingErrorSlot(Mutex<Option<PendingError>>);

impl PendingErrorSlot {
    /// Hold `error` in place of what the slot holds. Rooting the error may
    /// run Ruby's collector, whose marking takes a run's pins, so it is
    /// rooted before the slot is taken and the previous one let go after.
    pub(crate) fn replace(&self, error: MagnusError) {
        let pending_error = PendingError::new(error);
        let prev = lock(&self.0).replace(pending_error);
        drop(prev);
    }

    /// Take what the slot holds.
    pub(crate) fn take(&self) -> Option<PendingError> {
        lock(&self.0).take()
    }

    /// A copy of the error the slot holds, leaving it held.
    fn error(&self) -> Option<MagnusError> {
        lock(&self.0)
            .as_ref()
            .map(|pending_error| pending_error.error().clone())
    }
}

impl PendingError {
    /// Keep `error`, its exception rooted, on a thread holding the GVL.
    pub(crate) fn new(error: MagnusError) -> Self {
        Self {
            _exception: error.value().map(BoxValue::new),
            error,
        }
    }

    /// What was held, for the trace of the run it ended.
    pub(crate) fn error(&self) -> &MagnusError {
        &self.error
    }

    /// The error to raise again, as it was held.
    pub(crate) fn into_error(self) -> MagnusError {
        self.error
    }
}

// SAFETY: a `PendingError` is made, read, and dropped only on a thread holding the
// GVL, which is what its Ruby values need; the run's other threads see only the
// `pending` flag beside it.
unsafe impl Send for PendingError {}

/// Leave `error` pending unless it is a `StandardError`, which comes back for
/// the callback to answer the guest with.
pub(super) fn set_pending_unless_standard(
    ruby: &Ruby,
    error: MagnusError,
) -> Result<(), MagnusError> {
    if error.is_kind_of(ruby.exception_standard_error()) {
        return Err(error);
    }
    set_pending(error);
    Ok(())
}

/// What `question` answers, as `Result::ok`, for one whose failure the
/// callback reads as no answer: an interrupt that landed as Ruby was asked is
/// no such failure, and is left pending.
pub(super) fn ok_or_set_pending<T>(
    ruby: &Ruby,
    question: impl FnOnce() -> Result<T, MagnusError>,
) -> Option<T> {
    ok_unless_interrupted(ruby, question, &mut set_pending)
}

/// What `ok_or_set_pending` answers, the interrupt handed to `on_interrupt`. A
/// jump an earlier question was interrupted by keeps its target while this
/// one runs.
pub(super) fn ok_unless_interrupted<T>(
    ruby: &Ruby,
    question: impl FnOnce() -> Result<T, MagnusError>,
    on_interrupt: &mut dyn FnMut(MagnusError),
) -> Option<T> {
    let interrupt_of = |answer: &Result<T, MagnusError>| {
        let error = answer.as_ref().err()?;
        (!error.is_kind_of(ruby.exception_standard_error())).then(|| error.clone())
    };
    let answer = gvl::keep_jump_unless(question, interrupt_of);
    if let Some(interrupt) = interrupt_of(&answer) {
        on_interrupt(interrupt);
    }
    answer.ok()
}

/// Take the interrupts this `Thread` has, as `rb_thread_check_ints` does,
/// leaving what one raises pending, whatever its class: no callback asked for
/// it, so no guest is answered with it.
pub(super) fn check_interrupts() {
    let ruby = Ruby::get().expect("a Thread that was not given up holds the GVL");
    if let Err(error) = gvl::keep_pending_jump(|| ruby.thread_check_ints()) {
        set_pending(error);
    }
}

/// Leave `error` pending in the innermost run, as wasmtime's
/// `set_pending_exception` does in a Store, for the host to raise once the run
/// ends; the last one set wins, so an interrupt landing as a run ends for
/// another is not lost. Outside any run nothing would raise it again, so it
/// goes.
pub(super) fn set_pending(error: MagnusError) {
    let Some(activation) = innermost_activation() else {
        return;
    };
    activation.pending_error.replace(error);
    activation.errors_left.fetch_add(1, Ordering::SeqCst);
    activation.pending.store(true, Ordering::SeqCst);
}

/// How many errors the innermost run was left with, for `error_left_since`.
pub(super) fn errors_left() -> usize {
    innermost_activation().map_or(0, |activation| {
        activation.errors_left.load(Ordering::SeqCst)
    })
}

/// The error the innermost run holds, where it was left with it since
/// `errors_left` answered `before`.
pub(super) fn error_left_since(before: usize) -> Option<MagnusError> {
    (errors_left() != before).then(held_error).flatten()
}

/// Whether the run has an error pending for the host, asked on the run's caller or
/// on its guest's thread.
pub(super) fn pending() -> bool {
    match handoff::pending_flag() {
        Some(pending) => pending.load(Ordering::SeqCst),
        None => innermost_activation()
            .is_some_and(|activation| activation.pending.load(Ordering::SeqCst)),
    }
}

/// Interrupt `task` when what ends the run is already pending, so no wait of
/// the run outlasts the error and its guest stops, as Linux checks a pending
/// signal as a task goes to sleep or returns to user mode.
pub(super) fn interrupt_if_pending(task: &Task) {
    if pending() {
        task.interrupt();
    }
}

#[cfg(test)]
mod tests {
    use magnus::Fiber;
    use rb_sys_test_helpers::ruby_test;

    use super::*;

    /// How many `Fiber`s to make before one of them must stand where a
    /// collected one stood.
    const FIBERS: usize = 100_000;

    #[ruby_test]
    fn a_fiber_made_where_a_collected_one_stood_takes_a_number_of_its_own() {
        let ruby = Ruby::get().unwrap();
        let mut numbers = HashMap::new();
        let pair = (0..FIBERS).find_map(|index| {
            let fiber: Fiber = ruby.eval("Fiber.new {}").unwrap();
            if index % 1000 == 999 {
                ruby.gc_start();
            }
            let number = assign_number(fiber).unwrap();
            numbers
                .insert(fiber.as_raw(), number)
                .map(|old_number| (old_number, number))
        });
        let (old_number, number) = pair.expect("Ruby makes a Fiber where a collected one stood");
        assert_ne!(
            old_number, number,
            "a Fiber made at a collected one's address must take a number of its own, or its run \
             joins the collected one's"
        );
    }
}
