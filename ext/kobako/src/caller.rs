//! A run of a sandbox as its caller carries it out: the guest on a thread of
//! its own while the calling `Fiber` serves it, giving up the GVL while the guest
//! runs when the sandbox asks, and otherwise each quantum as CRuby's `Thread`s
//! do.
//!
//! `run` hands the guest to its thread and serves what it asks of Ruby in this
//! frame, holding the GVL. Ruby runs only where no guest frame stands, so a
//! raise, a trap handler, or a `Fiber` switch in a callback crosses none. What
//! Ruby delivers while the guest runs is held by the run before the next
//! callback starts, or as its caller gives up its quantum; what raises stops
//! the guest, and the run raises it once it ends.

use std::ffi::CString;
use std::os::raw::{c_char, c_int, c_long};
use std::panic::resume_unwind;
use std::ptr;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kobako_runtime::Delay;
use kobako_runtime::sched::{self, Task};

use magnus::TypedData;
use magnus::gc::Marker;
use magnus::rb_sys::{AsRawValue, FromRawValue};
use magnus::typed_data::DataTypeFunctions;
use magnus::{Error as MagnusError, RModule, Ruby, Value};

use super::current;
use super::errors;
use super::fork;
use super::gvl::keep_held_jump;
use super::handoff::{self, Message};
use super::park::{self, RubyParker};
use super::run;
use super::waiting::{WaitingRunGuard, WaitingRuns};

/// Run `f` as one run of a Sandbox on a guest's thread, serving what it asks of
/// Ruby here, giving up the GVL while it runs when `release` says so, and
/// handing back, beside what `f` answered, what the run kept for its caller to
/// raise once it is done with the run, and how long its guest waited for the
/// caller to take the GVL. The run has ended by then, so a run the caller
/// starts before raising is a run of its own. Each wait the run makes is
/// counted on `waiting_runs` while it waits.
///
/// `setup` builds what the guest runs inside the run, so each Ruby object it
/// pins is kept for the run.
pub(crate) fn run<R, F>(
    ruby: &Ruby,
    release: bool,
    waiting_runs: &Arc<WaitingRuns>,
    setup: impl FnOnce() -> Result<F, MagnusError>,
) -> Result<(R, Option<run::PendingError>, Delay), MagnusError>
where
    R: Send + 'static,
    F: FnOnce() -> R + Send + 'static,
{
    run::refuse_beside_guest(ruby)?;
    let scheduled = park::scheduler_takes_waits();
    let (guest, parker) = take_guest_thread(ruby, waiting_runs, scheduled)?;
    let parker = parker.map_or_else(|| run_parker(ruby, release && scheduled), Ok)?;
    let caller = ruby.obj_wrap(RunCaller {
        run: run::Run::new(ruby, release && scheduled),
        unstarted: Mutex::new(Some((guest, parker))),
        waiting: Mutex::new(None),
    });
    let returning = Returning(&caller);
    caller.wait_for_forks(ruby, waiting_runs)?;
    let f = setup()?;
    let (value, gvl) = serve(ruby, release, waiting_runs, &caller, f)?;
    // The caller took the GVL back without checking for interrupts, so one
    // that arrived as the run ended is still pending. Settling the run calls
    // Ruby, where it would raise and be lost or panic; it is held as the run
    // holds any other, and raised again once the run settles.
    run::hold_interrupts();
    fork::tell_pitchfork_past_trust(ruby);
    let held = caller.run.end();
    drop(returning);
    std::hint::black_box(caller);
    Ok((value, held, gvl))
}

/// What the run the calling `Fiber` starts sleeps on. A host that refuses it
/// raises `TrapError`, the run not started. `scheduled` says a `Fiber`
/// scheduler takes the run's waits.
fn run_parker(ruby: &Ruby, scheduled: bool) -> Result<Arc<RubyParker>, MagnusError> {
    RubyParker::for_run(ruby, scheduled)
        .map(Arc::new)
        .map_err(|err| errors::trap_err(ruby, format!("can't open a pipe to wait on: {err}")))
}

/// A guest thread for the run the calling `Fiber` starts, beside what the run
/// slept on where it waited for one. A run that holds nothing waits its turn
/// where the process keeps no more, counted on `waiting_runs` meanwhile, and
/// raises what Ruby raises into the wait. One that starts under another raises
/// `TrapError` there instead, as the run it starts under keeps a thread until
/// this one returns. `scheduled` says a `Fiber` scheduler takes the wait,
/// whether the run keeps the GVL or not.
fn take_guest_thread(
    ruby: &Ruby,
    waiting_runs: &Arc<WaitingRuns>,
    scheduled: bool,
) -> Result<(handoff::GuestThread, Option<Arc<RubyParker>>), MagnusError> {
    if let Some(guest) = handoff::GuestThread::take() {
        return Ok((guest, None));
    }
    if run::starts_under_another(ruby, scheduled) {
        return Err(errors::trap_err(
            ruby,
            "no guest thread is free for a run started under another",
        ));
    }
    let queued_run = match handoff::GuestThread::take_or_queue(run_parker(ruby, scheduled)?) {
        Ok((guest, parker)) => return Ok((guest, Some(parker))),
        Err(queued_run) => queued_run,
    };
    let waiter = ruby.obj_wrap(RunWaiter {
        queued_run,
        thread: ruby.thread_current().as_raw(),
        guards: Mutex::new(Some((
            WaitingRunGuard::new(waiting_runs),
            run::QueuedRunGuard::new(ruby),
        ))),
    });
    let guest = loop {
        // Ruby woke the `Thread` with no thread handed over: what it woke it
        // for is taken here, where the wait gave the GVL up itself and Ruby
        // raised nothing into it.
        let wakeup = waiter
            .queued_run
            .wait()
            .and_then(|handover| match handover {
                Some(guest) => Ok(Some(guest)),
                None => keep_held_jump(|| ruby.thread_check_ints()).map(|()| None),
            });
        match wakeup {
            Ok(Some(guest)) => break Ok(guest),
            Ok(None) => {}
            Err(error) => break Err(error),
        }
    };
    waiter.end();
    let parker = waiter.queued_run.parker();
    std::hint::black_box(waiter);
    guest.map(|guest| (guest, Some(parker)))
}

/// A run waiting for a guest thread as Ruby's collector sees it, counted
/// among its Sandbox's runs waiting. It stands on the caller's stack while
/// the caller waits, so the collector frees it with a `Fiber` left suspended in
/// the wait and never resumed, and the wait ends the same way as one the
/// caller left.
#[derive(TypedData)]
#[magnus(class = "Kobako::RunWaiter", free_immediately, mark, size)]
struct RunWaiter {
    queued_run: Arc<handoff::QueuedRun>,
    /// The `Thread` waiting, marked so it stays where its `QueuedRunGuard`
    /// knows it.
    thread: rb_sys::VALUE,
    /// What counts the run among its Sandbox's waiting and its `Thread` among
    /// those with a run queued, held until the wait ends.
    guards: Mutex<Option<(WaitingRunGuard, run::QueuedRunGuard)>>,
}

impl RunWaiter {
    /// End the wait once: the run is counted waiting no more, and its place
    /// goes to the next one waiting. A forked child gives no place up, as the
    /// run waited in its parent's queue, whose locks a guest's thread left
    /// behind may hold.
    fn end(&self) {
        let guards = self
            .guards
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some((_waiting, mut queued_thread)) = guards
            && queued_thread.end()
        {
            self.queued_run.leave();
        }
    }
}

impl DataTypeFunctions for RunWaiter {
    fn mark(&self, marker: &Marker) {
        // SAFETY: the `Thread` is live, as this mark keeps it.
        marker.mark(unsafe { Value::from_raw(self.thread) });
    }
}

impl Drop for RunWaiter {
    fn drop(&mut self) {
        self.end();
    }
}

/// Run `f` on the guest thread `caller` holds, carrying the run's task, and
/// serve it until it ends, sleeping on the caller's parker meanwhile. Each job
/// it hands over runs here holding the GVL, in this frame, so what a callback
/// raises or switches to never crosses the guest's frames. A host with no
/// thread for the guest raises `TrapError`, the guest not started.
fn serve<R: Send + 'static>(
    ruby: &Ruby,
    release: bool,
    waiting_runs: &Arc<WaitingRuns>,
    caller: &RunCaller,
    f: impl FnOnce() -> R + Send + 'static,
) -> Result<(R, Delay), MagnusError> {
    let run = &caller.run;
    let (guest, parker) = lock(&caller.unstarted)
        .take()
        .expect("a run starts its guest once");
    let slot = Arc::new(Mutex::new(None));
    let guest_slot = slot.clone();
    let mailboxes = handoff::start(
        guest,
        parker,
        run.task(),
        !release,
        run.pending_flag(),
        waiting_runs.clone(),
        move || {
            let value = f();
            *guest_slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(value);
        },
    )
    .map_err(|err| errors::trap_err(ruby, format!("can't create Thread: {err}")))?;
    run.set_mailboxes(mailboxes.clone());
    let panic = sched::run_syscall(|| serve_mailboxes(&mailboxes));
    mailboxes.leave();
    if let Some(panic) = panic {
        resume_unwind(panic);
    }
    let value = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
    Ok((
        value.expect("a run that ended without a panic answered"),
        mailboxes.gvl_delay(),
    ))
}

/// A run's caller as Ruby's collector sees it, with all the run holds. It
/// stands on the caller's stack from the run's start to its end, so the
/// collector frees it with a `Fiber` left suspended in the run and never
/// resumed, wherever a trap handler or a callback switched away, and the run
/// ends without its caller. It marks the Ruby objects the run pinned, so they
/// go with it.
#[derive(TypedData)]
#[magnus(class = "Kobako::RunCaller", free_immediately, mark, size)]
struct RunCaller {
    run: run::Run,
    /// The guest thread the run took and what its caller sleeps on, until its
    /// guest starts.
    unstarted: Mutex<Option<(handoff::GuestThread, Arc<RubyParker>)>>,
    /// What counts the run among its Sandbox's waiting while it waits for a
    /// fork.
    waiting: Mutex<Option<WaitingRunGuard>>,
}

impl RunCaller {
    /// Wait until no fork is under way, counted in `waiting_runs`, its
    /// Sandbox's runs waiting, and raise what interrupts that wait. The GVL is
    /// given up meanwhile.
    fn wait_for_forks(
        &self,
        ruby: &Ruby,
        waiting_runs: &Arc<WaitingRuns>,
    ) -> Result<(), MagnusError> {
        if !self.run.waits_for_forks() {
            return Ok(());
        }
        *lock(&self.waiting) = Some(WaitingRunGuard::new(waiting_runs));
        let waited = self.run.wait_for_forks(ruby);
        lock(&self.waiting).take();
        waited
    }
}

/// Ends a run as its caller returns, by an error or a panic included, rather
/// than once the collector comes to it.
struct Returning<'a>(&'a RunCaller);

impl Drop for Returning<'_> {
    fn drop(&mut self) {
        self.0.run.end();
        lock(&self.0.unstarted).take();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl DataTypeFunctions for RunCaller {
    fn mark(&self, marker: &Marker) {
        for pin in self.run.state().pins() {
            // SAFETY: each is a live object the run pinned, unpinned only once
            // its holder lets it go.
            marker.mark(unsafe { Value::from_raw(pin) });
        }
    }
}

/// Defines `Kobako::RunCaller` and what tells which task a `Thread` carries
/// out. The quantum is read here, as close to where CRuby reads its own as an
/// extension stands.
pub(crate) fn register(kobako: RModule) -> Result<(), MagnusError> {
    let ruby = Ruby::get().expect("Ruby thread");
    crate::define_wrapped::<RunCaller>(&ruby, kobako, "RunCaller")?;
    crate::define_wrapped::<RunWaiter>(&ruby, kobako, "RunWaiter")?;
    current::register(&ruby, kobako)?;
    quantum();
    Ok(())
}

/// Run `f` on the guest's own stack, as a guest block a callback calls
/// re-enters the guest where its frames stand, serving the run meanwhile.
pub(crate) fn run_on_guest_stack<R>(mailboxes: &handoff::Mailboxes, f: impl FnOnce() -> R) -> R {
    mailboxes.hand_guest(f, || serve_mailboxes(mailboxes))
}

/// Serve what the guest hands over until the run ends or what was handed to it
/// is answered, with the panic it ended by.
fn serve_mailboxes(mailboxes: &handoff::Mailboxes) -> Option<handoff::Panic> {
    let task = Task::current();
    let release = !mailboxes.keeps_gvl();
    let mut gives_up = release;
    loop {
        let message = if gives_up {
            take_released(mailboxes, &task)
        } else {
            take_in_turn(mailboxes, &task)
        };
        match message {
            Message::Job(job) => {
                mailboxes.count_gvl_wait();
                // What Ruby delivered while the guest ran is the run's, held
                // before the callback starts, so it never lands in the
                // callback as if the callback raised it.
                keep_held_jump(run::hold_interrupts);
                mailboxes.answer(job);
            }
            Message::Wait(true) => gives_up = true,
            Message::Wait(false) => {
                mailboxes.count_gvl_wait();
                gives_up = release;
                mailboxes.begin_turn();
                mailboxes.resume();
            }
            Message::Answer(panic) | Message::Done(panic) => return panic,
        }
    }
}

/// What the guest hands over next, waited for keeping the GVL for what is left
/// of the caller's quantum, then giving it up to whichever `Thread` waits, as
/// CRuby's timer has a running `Thread` do. The mailbox is looked at once
/// before the time is judged, and nothing handed over starts the quantum
/// again, so a guest that never comes back, or one that never stops asking,
/// still lets the other `Thread`s run.
fn take_in_turn(mailboxes: &handoff::Mailboxes, task: &Task) -> Message {
    loop {
        if let Some(message) = mailboxes.take_within(mailboxes.turn_left(quantum())) {
            return message;
        }
        yield_turn(task);
        mailboxes.begin_turn();
    }
}

/// Hand the GVL to a `Thread` waiting for it, then take what Ruby delivered, as
/// `rb_thread_schedule` does, which gives nothing up when no `Thread` waits. What
/// that raises is the run's, held, and ends the guest as an interrupt does.
fn yield_turn(task: &Task) {
    let outcome = keep_held_jump(|| {
        magnus::rb_sys::protect(|| {
            // SAFETY: the caller holds the GVL, which `rb_thread_schedule`
            // gives up and takes back; it raises only into this `protect`.
            unsafe { rb_sys::rb_thread_schedule() };
            rb_sys::Qnil as rb_sys::VALUE
        })
    });
    if let Err(error) = outcome {
        run::keep(error);
    }
    run::interrupt_if_pending(task);
}

/// How long a run's caller keeps the GVL while it waits for its guest: the
/// quantum CRuby gives each `Thread`, which Ruby 3.4 and later read from
/// `RUBY_THREAD_TIMESLICE` as the process starts.
fn quantum() -> Duration {
    static QUANTUM: LazyLock<Duration> = LazyLock::new(|| {
        let reads_timeslice = (
            rb_sys::RUBY_API_VERSION_MAJOR,
            rb_sys::RUBY_API_VERSION_MINOR,
        ) >= (3, 4);
        let set = reads_timeslice
            .then(|| std::env::var("RUBY_THREAD_TIMESLICE").ok())
            .flatten()
            .and_then(|value| timeslice_ms(&value));
        Duration::from_millis(set.unwrap_or(DEFAULT_QUANTUM_MS).into())
    });
    *QUANTUM
}

/// CRuby's `thread_default_quantum_ms`.
const DEFAULT_QUANTUM_MS: u32 = 100;

/// The milliseconds `value` names as CRuby reads `RUBY_THREAD_TIMESLICE`:
/// `strtol` in any base, taken only above zero and within 32 bits.
fn timeslice_ms(value: &str) -> Option<u32> {
    unsafe extern "C" {
        fn strtol(text: *const c_char, end: *mut *mut c_char, base: c_int) -> c_long;
    }
    let text = CString::new(value).ok()?;
    // SAFETY: `text` is a NUL-terminated string alive across the call, and a
    // null `end` asks `strtol` not to say where it stopped.
    let quantum = unsafe { strtol(text.as_ptr(), ptr::null_mut(), 0) };
    u32::try_from(quantum).ok().filter(|&ms| ms > 0)
}

/// What the guest hands over next, the caller sleeping as Ruby has a `Thread`
/// wait, so Ruby gives the GVL up for it and a `Fiber` scheduler runs the
/// `Thread`'s other `Fiber`s meanwhile. The caller takes what Ruby woke the `Thread`
/// for, and interrupts the run where that raised, as the sender of a fatal
/// signal ends a Linux task's killable waits; the guest's own waits sleep on
/// meanwhile. The run holds what Ruby raised and raises it once it ends.
fn take_released(mailboxes: &handoff::Mailboxes, task: &Task) -> Message {
    loop {
        match mailboxes.take_parked() {
            Ok(Some(message)) => return message,
            Ok(None) => keep_held_jump(run::hold_interrupts),
            Err(error) => {
                run::keep(error);
                run::interrupt_if_pending(task);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use magnus::prelude::*;
    use rb_sys_test_helpers::ruby_test;

    use super::*;
    use crate::testing::{self, Pause};

    /// The guest did all it had to and has not yet told its caller, which
    /// sleeps without the GVL.
    static AS_THE_GUEST_ENDS: Pause = Pause::new();

    /// Whether a run whose guest does nothing held something for its caller.
    fn held_by_an_empty_run(ruby: &Ruby) -> bool {
        let waiting_runs = Arc::default();
        let (_, held, _) = run(ruby, true, &waiting_runs, || {
            Ok(|| AS_THE_GUEST_ENDS.reach())
        })
        .expect("a run whose guest does nothing ends");
        held.is_some()
    }

    #[ruby_test]
    fn a_run_keeps_the_fiber_it_is_on_from_moving() {
        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        let waiting_runs = Arc::default();
        let (pinned, _, _) = run(&ruby, true, &waiting_runs, || {
            let fiber = run::fiber_id();
            let pinned = run::current_run().is_some_and(|run| run.pins().contains(&fiber));
            Ok(move || pinned)
        })
        .expect("a run whose guest does nothing ends");
        assert!(
            pinned,
            "a run is found by the Fiber it started on, so the Fiber must be among what the \
             run keeps the collector from moving"
        );
    }

    // @behavior S-279
    #[ruby_test]
    fn an_interrupt_landing_as_a_run_ends_is_held_for_its_caller() {
        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        let held = testing::interrupted_at(&ruby, &AS_THE_GUEST_ENDS, held_by_an_empty_run)
            .and_then(bool::try_convert);
        assert_eq!(
            held.ok(),
            Some(true),
            "a Thread#raise landing after a run's guest ended and before its caller takes the \
             GVL back must be held for the caller to raise, not raised while the run settles"
        );
    }

    /// The lock is held across the fork as a guest's thread left behind holds
    /// it, so a child that takes it waits until its alarm kills it.
    #[cfg(unix)]
    #[ruby_test]
    fn a_forked_child_ends_a_wait_without_its_parents_queue() {
        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        let parker = RubyParker::for_run(&ruby, false).expect("a parker opens");
        let waiter = RunWaiter {
            queued_run: handoff::QueuedRun::unserved(Arc::new(parker)),
            thread: ruby.thread_current().as_raw(),
            guards: Mutex::new(Some((
                WaitingRunGuard::new(&Arc::default()),
                run::QueuedRunGuard::new(&ruby),
            ))),
        };
        let max_wait = testing::MAX_WAIT
            .as_secs()
            .try_into()
            .expect("the longest wait fits an alarm");
        let mut status: c_int = 0;
        waiter.queued_run.while_handing_over(|| {
            // SAFETY: the child ends the wait and exits, touching no Ruby.
            let child = unsafe { libc::fork() };
            if child == 0 {
                // SAFETY: SIGALRM's default action ends the child.
                unsafe {
                    libc::signal(libc::SIGALRM, libc::SIG_DFL);
                    libc::alarm(max_wait);
                }
                waiter.end();
                // SAFETY: the child exits at once.
                unsafe { libc::_exit(0) };
            }
            // SAFETY: reaping the child this test forked.
            unsafe { libc::waitpid(child, &raw mut status, 0) };
        });
        assert!(
            libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0,
            "a forked child collecting a run its parent had queued must end that wait without \
             a lock a guest's thread left behind may hold"
        );
    }
}
