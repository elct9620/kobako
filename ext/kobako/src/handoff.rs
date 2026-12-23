//! The thread a run's guest stands on, apart from the Fiber that called it.
//!
//! The guest's Wasm frames stay on a thread of its own, so a callback runs in
//! its caller's own frame: a Fiber switch, an interrupt, or a raise there
//! crosses no Wasm frame, and two Fibers' runs on one Thread each keep their
//! own guest stack. Whatever the guest needs of Ruby comes back to the caller
//! as a job, run where the caller waits. The caller returns only once its
//! guest has ended, as it holds the Ruby objects the guest reaches; the guest
//! owns all else it reads, so one whose caller never comes back goes on
//! without it.
//!
//! The guest's threads are kept for the next run once one ends, as starting a
//! thread costs more than a run handing one over; one idle past `MAX_IDLE`
//! ends.
//!
//! A process keeps no more of them carrying a run than the most its host app
//! may set, so its threads number its host app's own and that many, never
//! one more for each run. A run past them waits its turn holding
//! nothing, and a thread a run leaves goes to the first one waiting in the
//! same step.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, LocalKey};
use std::time::{Duration, Instant};

use kobako_runtime::Delay;
use kobako_runtime::fork::{Loan, ProcessLocal};
use kobako_runtime::sched::{self, Task};
use magnus::Error as MagnusError;

use super::park::RubyParker;
use super::spin::{Spinners, Window};

/// The stack a guest's thread runs on: the Engine's Wasm stack and the host
/// frames of the calls beneath it.
const GUEST_STACK: usize = 8 << 20;

/// One thread's window for one of the waits it makes, kept from a run to the
/// next, as a run has too few waits to size one.
type KeptWindow = &'static LocalKey<Cell<Window>>;

thread_local! {
    // A caller's wait for what its guest hands over.
    static CALLER_WINDOW: Cell<Window> = const { Cell::new(Window::new()) };
    // A guest's wait for its caller's reply.
    static GUEST_WINDOW: Cell<Window> = const { Cell::new(Window::new()) };
    // A guest's thread waiting for its next run.
    static IDLE_WINDOW: Cell<Window> = const { Cell::new(Window::new()) };
}

/// How long a guest's thread waits idle for the next run before it ends, as
/// tokio's blocking pool keeps an idle thread.
const MAX_IDLE: Duration = Duration::from_secs(10);

pub(crate) type Panic = Box<dyn Any + Send>;

/// Work handed from one side to the other, which the hander waits on.
type Job = Box<dyn FnOnce() + Send>;

/// What the guest's thread hands its caller.
pub(crate) enum Message {
    /// Run this with the GVL held, then answer.
    Job(Job),
    /// The guest waits for a lock or an event: give the GVL up until it says
    /// it is done, then answer once it is held again.
    Wait(bool),
    /// What the guest ran for the caller ended, with the panic it ended by.
    Answer(Option<Panic>),
    /// The run ended, with the panic it ended by.
    Done(Option<Panic>),
}

/// What the caller hands the guest's thread while it waits.
enum Reply {
    /// What the guest asked for ended, with the panic it ended by.
    Answer(Option<Panic>),
    /// Run this on the guest's stack, as a guest block a callback runs, then
    /// answer.
    Job(Job),
}

/// What one thread hands another in order, which waits for the next. A side
/// may hand over twice before the other looks, as a guest that begins a wait
/// may ask for a signal to be handled before its caller saw the wait begin.
struct Mailbox<T> {
    values: Mutex<VecDeque<T>>,
    filled: AtomicBool,
    arrived: Condvar,
    spinners: Arc<Spinners>,
    /// The waiting thread's window for this wait.
    window: KeptWindow,
}

impl<T> Mailbox<T> {
    fn new(spinners: Arc<Spinners>, window: KeptWindow) -> Self {
        Self {
            values: Mutex::new(VecDeque::new()),
            filled: AtomicBool::new(false),
            arrived: Condvar::new(),
            spinners,
            window,
        }
    }

    /// What is there now, or `None` without waiting.
    fn try_take(&self) -> Option<T> {
        let mut values = self.values.lock().unwrap_or_else(PoisonError::into_inner);
        let value = values.pop_front();
        self.filled.store(!values.is_empty(), Ordering::Release);
        value
    }

    fn put(&self, value: T) {
        let mut values = self.values.lock().unwrap_or_else(PoisonError::into_inner);
        values.push_back(value);
        self.filled.store(true, Ordering::Release);
        self.arrived.notify_one();
    }

    fn take(&self) -> T {
        let wait = self.begin_wait();
        let mut values = self.values.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(value) = values.pop_front() {
                self.filled.store(!values.is_empty(), Ordering::Release);
                drop(values);
                self.end_wait(wait);
                return value;
            }
            values = self
                .arrived
                .wait(values)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// The next value, or `None` once `limit` passes without one.
    fn take_within(&self, limit: Duration) -> Option<T> {
        let wait = self.begin_wait();
        let ends = Instant::now() + limit;
        let mut values = self.values.lock().unwrap_or_else(PoisonError::into_inner);
        let value = loop {
            if let Some(value) = values.pop_front() {
                self.filled.store(!values.is_empty(), Ordering::Release);
                break Some(value);
            }
            let Some(timeout) = ends.checked_duration_since(Instant::now()) else {
                break None;
            };
            values = self
                .arrived
                .wait_timeout(values, timeout)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        };
        drop(values);
        match value {
            Some(_) => self.end_wait(wait),
            // Nothing came for as long as the caller allowed, so no spin
            // would have met it.
            None => self.give_up_wait(wait),
        }
        value
    }

    /// Spin for the waiting thread's window, and answer when the wait began
    /// where the spin left it unmet. A wait its spin met sizes nothing.
    fn begin_wait(&self) -> Option<Instant> {
        let start = Instant::now();
        self.spinners
            .spin(&self.filled, self.window.with(Cell::get));
        (!self.filled.load(Ordering::Acquire)).then_some(start)
    }

    /// Size the waiting thread's window by a wait that went on past its spin
    /// and was met.
    fn end_wait(&self, unmet_from: Option<Instant>) {
        if let Some(start) = unmet_from {
            self.size_window(start.elapsed());
        }
    }

    /// Size the waiting thread's window by a wait that went on past its spin
    /// and was given up.
    fn give_up_wait(&self, unmet_from: Option<Instant>) {
        if unmet_from.is_some() {
            self.size_window(Duration::MAX);
        }
    }

    fn size_window(&self, wait: Duration) {
        self.window
            .with(|window| window.set(window.get().resize(wait)));
    }
}

/// Both directions between one run's caller and its guest's thread.
pub(crate) struct Line {
    to_caller: Mailbox<Message>,
    to_guest: Mailbox<Reply>,
    /// What the caller sleeps on while it waits for its guest having given
    /// the GVL up, as Ruby has the `Thread` wait, until the caller is done
    /// with the run.
    caller: Mutex<Option<Arc<RubyParker>>>,
    /// Whether the caller sleeps there, so a message wakes it.
    parked: AtomicBool,
    /// Whether the run keeps the GVL while its guest runs, so a wait hands it
    /// back to the caller to give up, and the caller gives it up each quantum.
    keeps_gvl: bool,
    /// When the caller last took the GVL, which its quantum counts from.
    turn: Mutex<Instant>,
    pending: Arc<AtomicBool>,
    /// Whether the caller is gone for good, as a Fiber left suspended in a
    /// callback and collected is.
    abandoned: AtomicBool,
    /// Whether the guest ended, every lock it took let go.
    ended: AtomicBool,
    /// Ends the run's waits once its caller is gone.
    interrupt: Task,
    /// How many runs of the caller's Sandbox wait now, this one among them
    /// while it waits.
    waiting_runs: Arc<AtomicUsize>,
    /// When the guest last asked its caller for an answer, until the caller
    /// takes the ask up.
    asked_at: Mutex<Option<Instant>>,
    /// How many times the guest waited for its caller to take the GVL and
    /// take an ask up, and how long in all.
    gvl_waits: Mutex<(u64, Duration)>,
    /// Whether the caller runs what the guest asked of it, the guest waiting
    /// for its answer.
    answering: AtomicBool,
}

impl Line {
    /// Whether the guest waits for its caller to answer what it asked, so a
    /// run the caller starts now nests in this one.
    pub(crate) fn is_answering(&self) -> bool {
        self.answering.load(Ordering::SeqCst)
    }

    /// Count the wait from the guest's last ask until now, as the caller,
    /// holding the GVL, takes the ask up.
    pub(crate) fn count_gvl_wait(&self) {
        let asked_at = self
            .asked_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(at) = asked_at {
            let mut waits = self
                .gvl_waits
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            waits.0 += 1;
            waits.1 += at.elapsed();
        }
    }

    /// The run's waits for its caller to take the GVL, as its usage's delay.
    pub(crate) fn gvl_delay(&self) -> Delay {
        let (count, total) = *self
            .gvl_waits
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut delay = Delay::default();
        delay.count = count;
        delay.total = total.as_secs_f64();
        delay
    }

    /// Have the guest go on without its caller: what it waits on is answered
    /// with nothing, and nothing more is handed over.
    pub(crate) fn abandon(&self) {
        self.abandoned.store(true, Ordering::SeqCst);
        self.leave();
        self.interrupt.interrupt();
        self.to_guest.put(Reply::Answer(None));
    }

    fn is_abandoned(&self) -> bool {
        self.abandoned.load(Ordering::SeqCst)
    }

    /// Whether the guest ended, as a run whose caller is gone stays in
    /// progress until then.
    pub(crate) fn has_ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }

    /// What the guest hands over within `limit`, looked for once even when
    /// `limit` is nothing.
    pub(crate) fn take_within(&self, limit: Duration) -> Option<Message> {
        self.to_caller.take_within(limit)
    }

    /// What is left of the caller's quantum.
    pub(crate) fn turn_left(&self, quantum: Duration) -> Duration {
        let turn = *self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        quantum.saturating_sub(turn.elapsed())
    }

    /// Start the caller's quantum, as it took the GVL back.
    pub(crate) fn begin_turn(&self) {
        *self.turn.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    /// What the guest hands over next, the caller sleeping as Ruby has a
    /// `Thread` wait until there is something. `None` where Ruby woke the
    /// `Thread` first, and `Err` with what Ruby raised into the sleep.
    pub(crate) fn take_parked(&self) -> Result<Option<Message>, MagnusError> {
        if let Some(message) = self.to_caller.try_take() {
            return Ok(Some(message));
        }
        // Said before the second look, so a message handed over between the
        // look and the sleep wakes the sleep.
        self.parked.store(true, Ordering::SeqCst);
        if let Some(message) = self.to_caller.try_take() {
            self.parked.store(false, Ordering::SeqCst);
            return Ok(Some(message));
        }
        let outcome = self.caller().map_or(Ok(()), |caller| caller.wait(None));
        self.parked.store(false, Ordering::SeqCst);
        outcome.map(|()| self.to_caller.try_take())
    }

    /// Hand `message` to the caller, waking it where it sleeps.
    fn tell_caller(&self, message: Message) {
        self.to_caller.put(message);
        if self.parked.swap(false, Ordering::SeqCst)
            && let Some(caller) = self.caller()
        {
            caller.unpark();
        }
    }

    fn caller(&self) -> Option<Arc<RubyParker>> {
        self.caller
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Let go of what the caller slept on, as it is done with the run: it
    /// served the run to its end, or is gone for good.
    pub(crate) fn leave(&self) {
        self.caller
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }

    /// Whether the run keeps the GVL while its guest runs.
    pub(crate) fn keeps_gvl(&self) -> bool {
        self.keeps_gvl
    }

    /// Run `job` as the guest asked, then answer it.
    pub(crate) fn answer(&self, job: Job) {
        self.answering.store(true, Ordering::SeqCst);
        let panic = catch_unwind(AssertUnwindSafe(job)).err();
        self.answering.store(false, Ordering::SeqCst);
        self.to_guest.put(Reply::Answer(panic));
    }

    /// Answer a wait once the GVL is held again.
    pub(crate) fn resume(&self) {
        self.to_guest.put(Reply::Answer(None));
    }

    /// Hand `f` to the guest's thread, which waits for an answer of its own,
    /// to run on the guest's stack, while `serve` serves the line until
    /// `Message::Answer` and hands back the panic it carried.
    pub(crate) fn hand_guest<R>(
        &self,
        f: impl FnOnce() -> R,
        serve: impl FnOnce() -> Option<Panic>,
    ) -> R {
        let mut result = None;
        let job: Box<dyn FnOnce() + Send + '_> =
            Box::new(AssertSend(|| result = Some(f())).into_fn());
        // SAFETY: only the lifetime is erased; `serve` returns only once the
        // guest ran the job or caught its panic, so nothing it borrows is gone
        // first.
        let job: Job = unsafe { std::mem::transmute(job) };
        // The guest runs again until it answers, then waits as before.
        let answering = self.answering.swap(false, Ordering::SeqCst);
        self.to_guest.put(Reply::Job(job));
        let panic = serve();
        self.answering.store(answering, Ordering::SeqCst);
        if let Some(panic) = panic {
            resume_unwind(panic);
        }
        result.expect("an answered job ran")
    }

    /// Hand `message` to the caller and wait for its answer, running on this
    /// stack what the caller hands over meanwhile.
    fn ask(&self, message: Message) {
        *self.asked_at.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        self.tell_caller(message);
        loop {
            match self.to_guest.take() {
                Reply::Answer(panic) => {
                    if let Some(panic) = panic {
                        resume_unwind(panic);
                    }
                    return;
                }
                Reply::Job(job) => {
                    let panic = catch_unwind(AssertUnwindSafe(job)).err();
                    self.tell_caller(Message::Answer(panic));
                }
            }
        }
    }
}

thread_local! {
    // The run a guest's thread carries out, while it does.
    static LINE: RefCell<Option<Arc<Line>>> = const { RefCell::new(None) };
}

fn line() -> Option<Arc<Line>> {
    LINE.with(|line| line.borrow().clone())
}

/// Whether the calling thread is a guest's, asking its caller for what needs
/// Ruby.
pub(crate) fn is_on_guest() -> bool {
    LINE.with(|line| line.borrow().is_some())
}

/// The run's pending flag, on a guest's thread.
pub(crate) fn pending_flag() -> Option<Arc<AtomicBool>> {
    line().map(|line| line.pending.clone())
}

/// Run `f` on the caller of the guest the calling thread carries, holding the
/// GVL, and answer what it does; `None` once the caller is gone, as nothing
/// of Ruby is left to run it.
pub(crate) fn run_on_caller<R>(f: impl FnOnce() -> R) -> Option<R> {
    let line = line().expect("only a guest's thread hands work to its caller");
    if line.is_abandoned() {
        return None;
    }
    let mut result = None;
    let job: Box<dyn FnOnce() + Send + '_> = Box::new(AssertSend(|| result = Some(f())).into_fn());
    // SAFETY: only the lifetime is erased; `ask` returns only once the caller
    // ran the job, caught its panic, or is gone and never runs it, so nothing
    // it borrows is gone first.
    let job: Job = unsafe { std::mem::transmute(job) };
    line.ask(Message::Job(job));
    result
}

/// Run `sleep` with the GVL given up for it, when the run keeps the GVL; the
/// caller gives it up and takes it back around the sleep. The guest then
/// waits for its caller to hold the GVL again, which is no part of what it
/// slept on.
pub(crate) fn wait_releasing(sleep: &mut dyn FnMut()) {
    let line = line().expect("only a guest's thread waits through its caller");
    if !line.keeps_gvl || line.is_abandoned() {
        return sleep();
    }
    line.tell_caller(Message::Wait(true));
    sleep();
    sched::wait_to_run(|| line.ask(Message::Wait(false)));
}

/// One wait of a guest's thread, counted among its Sandbox's runs waiting
/// from its first sleep until it goes. A wait may sleep many times over, as
/// one for a lock sleeps again once its turn is handed to it, and the run
/// waits through all of them.
pub(crate) struct CountedWait {
    waiting_runs: Arc<AtomicUsize>,
    slept: AtomicBool,
}

impl CountedWait {
    /// A wait of the calling guest's thread, not yet asleep.
    pub(crate) fn for_guest() -> Self {
        let line = line().expect("only a guest's thread waits through its caller");
        Self::new(line.waiting_runs.clone())
    }

    fn new(waiting_runs: Arc<AtomicUsize>) -> Self {
        Self {
            waiting_runs,
            slept: AtomicBool::new(false),
        }
    }

    /// Count the wait from this sleep on, if no sleep of its counted it yet.
    pub(crate) fn count_sleep(&self) {
        if !self.slept.swap(true, Ordering::SeqCst) {
            self.waiting_runs.fetch_add(1, Ordering::SeqCst);
        }
    }
}

impl Drop for CountedWait {
    fn drop(&mut self) {
        if *self.slept.get_mut() {
            self.waiting_runs.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Run `wait`, counted in `waiting_runs`, a Sandbox's runs waiting, until it
/// returns, whatever way it ends.
pub(crate) fn count_waiting<R>(waiting_runs: &AtomicUsize, wait: impl FnOnce() -> R) -> R {
    waiting_runs.fetch_add(1, Ordering::SeqCst);
    let _ends = WaitEnd(waiting_runs);
    wait()
}

/// Takes a wait off the count of its Sandbox's runs waiting once it goes.
struct WaitEnd<'a>(&'a AtomicUsize);

impl Drop for WaitEnd<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A closure whose captures the other side touches only while this side
/// waits for it, so it crosses threads though they are not `Send`.
struct AssertSend<F>(F);

// SAFETY: see the type; the side that made it waits until it ran.
unsafe impl<F> Send for AssertSend<F> {}

impl<F: FnOnce()> AssertSend<F> {
    fn into_fn(self) -> impl FnOnce() + Send {
        move || {
            let this = self;
            (this.0)()
        }
    }
}

/// The job a guest's thread takes to carry out one run, which hands back the
/// report that the run ended. The thread is listed idle before its caller
/// gets that report, so a caller that runs again at once finds it.
type GuestJob = Box<dyn FnOnce() -> Job + Send>;

/// A guest's thread waiting for the next run.
struct Worker {
    jobs: Arc<Mailbox<GuestJob>>,
}

/// The fewest guest threads a process keeps: one `Thread`'s run and a run
/// nested in its callback each stand on one.
pub(crate) const MIN_GUEST_THREADS: usize = 2;

/// This process's own guest threads: those waiting for a run, the runs
/// waiting for one, and the waits spinning on either side of a run, so a
/// forked child counts none of its parent's.
struct GuestThreads {
    /// The threads waiting for a run.
    idle_threads: Vec<Worker>,
    /// The threads started and not ended, with those a run is about to start.
    started_threads: usize,
    /// The most threads that carry a run at once: one for each CPU the
    /// process may use, until the host app sets another.
    max: usize,
    /// The runs waiting for a thread, the first to come first.
    queued_runs: VecDeque<Arc<QueuedRun>>,
    spinners: Arc<Spinners>,
}

impl GuestThreads {
    fn new() -> Self {
        Self {
            idle_threads: Vec::new(),
            started_threads: 0,
            max: thread::available_parallelism()
                .map_or(MIN_GUEST_THREADS, |cpus| cpus.get().max(MIN_GUEST_THREADS)),
            queued_runs: VecDeque::new(),
            spinners: Arc::new(Spinners::new()),
        }
    }

    /// A thread for one run, while fewer than the most carry one: an idle
    /// thread, or leave to start one. Lowering the most leaves the threads
    /// past it idle, and each ends as an idle thread does.
    fn take(&mut self) -> Option<GuestThread> {
        if self.started_threads - self.idle_threads.len() >= self.max {
            return None;
        }
        let worker = self.idle_threads.pop();
        if worker.is_none() {
            self.started_threads += 1;
        }
        Some(GuestThread::new(worker))
    }

    /// Hand a thread to each run waiting for one, the first to come first,
    /// while the most has room, and answer the runs to wake.
    fn serve_queued(&mut self) -> Vec<Arc<QueuedRun>> {
        let mut to_wake = Vec::new();
        while !self.queued_runs.is_empty() {
            let Some(guest) = self.take() else { break };
            let run = self.queued_runs.pop_front().expect("a run waits");
            *run.guest.lock().unwrap_or_else(PoisonError::into_inner) = Some(guest);
            to_wake.push(run);
        }
        to_wake
    }
}

static GUEST_THREADS: ProcessLocal<GuestThreads> = ProcessLocal::new();

/// Run `f` on this process's guest threads.
fn with_guest_threads<R>(f: impl FnOnce(&mut GuestThreads) -> R) -> R {
    GUEST_THREADS.with(|guests| f(guests.get_or_insert_with(GuestThreads::new)))
}

/// One guest thread taken for a run. A run that never starts on it gives it
/// back as it lets go.
pub(crate) struct GuestThread {
    /// The thread waiting for the run's job, or none where the run has
    /// leave to start one, counted among the threads started. A forked child
    /// has neither: the thread stayed with its parent.
    worker: Loan<Option<Worker>>,
    /// Whether the run still holds the thread, its job not handed over.
    held: bool,
}

impl GuestThread {
    fn new(worker: Option<Worker>) -> Self {
        Self {
            worker: Loan::new(worker),
            held: true,
        }
    }

    /// The most guest threads that carry a run at once.
    pub(crate) fn max() -> usize {
        with_guest_threads(|guests| guests.max)
    }

    /// Set the most guest threads that carry a run at once, no fewer than
    /// `MIN_GUEST_THREADS`. Raising it starts the waiting runs it has room
    /// for at once; a lower one ends no run, and the next one waits.
    pub(crate) fn set_max(max: usize) {
        wake(with_guest_threads(|guests| {
            guests.max = max;
            guests.serve_queued()
        }));
    }

    /// A guest thread for a run that starts under another, which keeps a
    /// thread until this one returns: `None` where every thread carries a
    /// run, as waiting for one would never end.
    pub(crate) fn take() -> Option<Self> {
        with_guest_threads(GuestThreads::take)
    }

    /// A guest thread for a run that holds nothing yet, handed back with its
    /// `caller`, or its place among those waiting where every thread carries a
    /// run. Taking a thread and standing behind the others are one step, so a
    /// thread left meanwhile is never missed.
    pub(crate) fn take_or_queue(
        caller: Arc<RubyParker>,
    ) -> Result<(Self, Arc<RubyParker>), Arc<QueuedRun>> {
        with_guest_threads(|guests| match guests.take() {
            Some(guest) => Ok((guest, caller)),
            None => {
                let run = Arc::new(QueuedRun {
                    caller,
                    guest: Mutex::new(None),
                });
                guests.queued_runs.push_back(run.clone());
                Err(run)
            }
        })
    }
}

impl Drop for GuestThread {
    fn drop(&mut self) {
        if self.held
            && let Some(worker) = self.worker.take_back()
        {
            give(worker);
        }
    }
}

/// Give `worker` back, or leave to start a thread, and hand what the most
/// has room for to the runs waiting: both are one step under the threads'
/// lock, so no run that comes later takes a thread first.
fn give(worker: Option<Worker>) {
    wake(with_guest_threads(|guests| {
        match worker {
            Some(worker) => guests.idle_threads.push(worker),
            None => guests.started_threads -= 1,
        }
        guests.serve_queued()
    }));
}

/// Wake each run handed a thread, the threads' lock let go.
fn wake(runs: Vec<Arc<QueuedRun>>) {
    for run in runs {
        run.caller.unpark();
    }
}

/// A run's place among those waiting for a guest thread.
pub(crate) struct QueuedRun {
    /// What the run's caller sleeps on, as Ruby has a `Thread` wait, so a
    /// `Fiber` scheduler runs the `Thread`'s other `Fiber`s meanwhile.
    caller: Arc<RubyParker>,
    /// The thread handed to the run, until it takes it.
    guest: Mutex<Option<GuestThread>>,
}

impl QueuedRun {
    /// The thread handed to the run, the caller sleeping until there is one
    /// or Ruby wakes it. `None` where Ruby woke it first, and `Err` with what
    /// Ruby raised into the sleep.
    pub(crate) fn wait(&self) -> Result<Option<GuestThread>, MagnusError> {
        if let Some(guest) = self.take_handed() {
            return Ok(Some(guest));
        }
        self.caller.wait(None)?;
        Ok(self.take_handed())
    }

    /// What the run's caller sleeps on, for it to wait for its guest on too.
    pub(crate) fn parker(&self) -> Arc<RubyParker> {
        self.caller.clone()
    }

    fn take_handed(&self) -> Option<GuestThread> {
        self.guest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Give the run's place up, as its caller waits no more. A thread handed
    /// to it meanwhile and not taken goes to the next run waiting.
    pub(crate) fn leave(self: &Arc<Self>) {
        with_guest_threads(|guests| guests.queued_runs.retain(|run| !Arc::ptr_eq(run, self)));
        drop(self.take_handed());
    }

    /// A run in line no guest thread was handed to, whatever threads are free.
    #[cfg(test)]
    pub(crate) fn unserved(caller: Arc<RubyParker>) -> Arc<Self> {
        Arc::new(Self {
            caller,
            guest: Mutex::new(None),
        })
    }

    /// Run `f` while the run's lock is held, as a guest's thread handing
    /// itself over holds it.
    #[cfg(test)]
    pub(crate) fn while_handing_over<R>(&self, f: impl FnOnce() -> R) -> R {
        let _guest = self.guest.lock().unwrap_or_else(PoisonError::into_inner);
        f()
    }
}

/// Start `run` on `guest` carrying `task`, and hand back the line its caller
/// serves until `Message::Done`, sleeping on `caller`. The run owns all it
/// reads, as its caller may never come back for it. A host with no thread to
/// start for it answers why, and the run never starts.
pub(crate) fn start(
    mut guest: GuestThread,
    caller: Arc<RubyParker>,
    task: Task,
    keeps_gvl: bool,
    pending: Arc<AtomicBool>,
    waiting_runs: Arc<AtomicUsize>,
    run: impl FnOnce() + Send + 'static,
) -> io::Result<Arc<Line>> {
    let spinners = with_guest_threads(|guests| guests.spinners.clone());
    let line = Arc::new(Line {
        to_caller: Mailbox::new(spinners.clone(), &CALLER_WINDOW),
        to_guest: Mailbox::new(spinners.clone(), &GUEST_WINDOW),
        caller: Mutex::new(Some(caller)),
        parked: AtomicBool::new(false),
        keeps_gvl,
        turn: Mutex::new(Instant::now()),
        pending,
        abandoned: AtomicBool::new(false),
        ended: AtomicBool::new(false),
        interrupt: task.clone(),
        waiting_runs,
        asked_at: Mutex::new(None),
        gvl_waits: Mutex::new((0, Duration::ZERO)),
        answering: AtomicBool::new(false),
    });
    let guest_line = line.clone();
    let guest_job: GuestJob = Box::new(move || {
        LINE.with(|line| *line.borrow_mut() = Some(guest_line.clone()));
        let panic = catch_unwind(AssertUnwindSafe(|| task.carry(run))).err();
        LINE.with(|line| *line.borrow_mut() = None);
        guest_line.ended.store(true, Ordering::SeqCst);
        Box::new(move || guest_line.tell_caller(Message::Done(panic)))
    });
    match guest.worker.take() {
        Some(worker) => worker.jobs.put(guest_job),
        // A thread the host refuses leaves `guest` to give its leave back.
        None => spawn(guest_job, spinners)?,
    }
    guest.held = false;
    Ok(line)
}

/// Start a guest's thread on `first`, which waits for the next once a run
/// ends.
fn spawn(first: GuestJob, spinners: Arc<Spinners>) -> io::Result<()> {
    let jobs = Arc::new(Mailbox::new(spinners, &IDLE_WINDOW));
    jobs.put(first);
    thread::Builder::new()
        .name("kobako-guest".into())
        .stack_size(GUEST_STACK)
        .spawn(move || {
            loop {
                let job = match jobs.take_within(MAX_IDLE) {
                    Some(job) => job,
                    None if leave_idle(&jobs) => return,
                    // A caller took this thread as the limit passed: its job
                    // comes, or the thread is given back idle and waits again.
                    None => continue,
                };
                let report = job();
                give(Some(Worker { jobs: jobs.clone() }));
                report();
            }
        })?;
    Ok(())
}

/// Take the thread waiting on `jobs` off the idle list, unless a caller took
/// it first; both happen under the list's lock, so never both.
fn leave_idle(jobs: &Arc<Mailbox<GuestJob>>) -> bool {
    with_guest_threads(|guests| {
        let idle_threads = &mut guests.idle_threads;
        match idle_threads
            .iter()
            .position(|worker| Arc::ptr_eq(&worker.jobs, jobs))
        {
            Some(at) => {
                idle_threads.swap_remove(at);
                guests.started_threads -= 1;
                true
            }
            None => false,
        }
    })
}

#[cfg(test)]
mod tests {
    use rb_sys_test_helpers::ruby_test;

    use super::*;

    #[ruby_test]
    fn a_guest_thread_no_run_started_on_is_there_for_the_next_run() {
        let taken: Vec<GuestThread> = std::iter::from_fn(GuestThread::take).collect();
        assert!(
            GuestThread::take().is_none(),
            "a run starting under another must find no guest thread once every one is taken"
        );
        let kept = taken.len();
        drop(taken);
        let again: Vec<GuestThread> = std::iter::from_fn(GuestThread::take).collect();
        assert_eq!(
            again.len(),
            kept,
            "every guest thread taken for a run that never started must be there for the next \
             runs to take"
        );
    }

    /// An idle guest thread taken for a run, one started first where the
    /// process has none. It needs no Ruby, and runs longer than a Ruby test
    /// may, so it stands beside them.
    fn idle_guest() -> GuestThread {
        let give_up = Instant::now() + MAX_IDLE;
        loop {
            let mut guest = GuestThread::take().expect("a guest thread is free for the test");
            if guest.worker.is_some() {
                return guest;
            }
            assert!(
                Instant::now() < give_up,
                "no started guest thread went idle"
            );
            let spinners = with_guest_threads(|guests| guests.spinners.clone());
            spawn(Box::new(|| Box::new(|| {})), spinners).expect("the host starts a guest thread");
            guest.held = false;
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// A mailbox nothing is handed over on, its waiting thread's window
    /// open for `window`.
    fn silent_mailbox(window: Window) -> Mailbox<()> {
        IDLE_WINDOW.with(|kept| kept.set(window));
        Mailbox::new(Arc::new(Spinners::new()), &IDLE_WINDOW)
    }

    /// A window five waits met just after their spin opened.
    fn open_window() -> Window {
        (0..5).fold(Window::new(), |window, _| {
            window.resize(Duration::from_micros(190))
        })
    }

    #[test]
    fn a_wait_spins_for_as_long_as_its_threads_last_waits_sized_before_it_sleeps() {
        let given_up = |window| {
            let mailbox = silent_mailbox(window);
            let begun = Instant::now();
            assert!(mailbox.take_within(Duration::ZERO).is_none());
            (begun.elapsed(), IDLE_WINDOW.with(Cell::get))
        };
        // The first wait also pays for what a thread sets up once.
        given_up(Window::new());
        let (unspun, window) = given_up(Window::new());
        assert_eq!(
            window,
            Window::new(),
            "a wait given up with no spin must leave the next one sleeping at once"
        );
        let (spun, window) = given_up(open_window());
        assert!(
            spun >= unspun + Duration::from_micros(100),
            "a wait whose last ones were met soon must spin before it gives up, \
             and took {spun:?} where one that never spins took {unspun:?}"
        );
        assert_ne!(
            window,
            open_window(),
            "a wait given up after its spin must shorten the next spin"
        );
    }

    #[test]
    fn a_wait_counts_once_from_its_first_sleep_until_it_goes_however_often_it_sleeps() {
        let waiting_runs = Arc::new(AtomicUsize::new(0));
        let counted = || waiting_runs.load(Ordering::SeqCst);
        let wait = CountedWait::new(waiting_runs.clone());
        let before = counted();
        wait.count_sleep();
        let asleep = counted();
        wait.count_sleep();
        let asleep_again = counted();
        drop(wait);
        drop(CountedWait::new(waiting_runs.clone()));
        assert_eq!(
            [before, asleep, asleep_again, counted()],
            [0, 1, 1, 0],
            "a wait must count among the runs waiting from its first sleep through each \
             later one, and no longer once it goes; one that never slept must count nothing"
        );
    }

    #[test]
    fn an_idle_guest_thread_taken_as_its_limit_passes_and_given_back_still_ends() {
        let guest = idle_guest();
        let thread = Arc::downgrade(&guest.worker.as_ref().expect("an idle thread").jobs);
        thread::sleep(MAX_IDLE + Duration::from_secs(1));
        drop(guest);
        let give_up = Instant::now() + MAX_IDLE * 3;
        while thread.strong_count() > 0 && Instant::now() < give_up {
            thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(
            thread.strong_count(),
            0,
            "a guest thread taken for a run as its idle limit passed, and given back with no run \
             started on it, must end once it stays idle for the limit again"
        );
    }
}
