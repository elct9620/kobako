//! A run of a Sandbox as its caller carries it out: the guest on a thread of
//! its own while the calling Fiber serves it, giving up the GVL while the guest
//! runs when the Sandbox asks, and otherwise each quantum as CRuby's Threads
//! do.
//!
//! `run` hands the guest to its thread and serves what it asks of Ruby in this
//! frame, holding the GVL. Ruby runs only where no guest frame stands, so a
//! raise, a trap handler, or a Fiber switch in a callback crosses none. What
//! Ruby delivers while the guest runs is held by the run before the next
//! callback starts, or as its caller gives up its quantum; what raises stops
//! the guest, and the run raises it once it ends.

use std::ffi::CString;
use std::os::raw::{c_char, c_int, c_long, c_void};
use std::panic::resume_unwind;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use kobako_runtime::sched::{run_interruptible, Current, Task};
use kobako_runtime::Delay;

use magnus::gc::Marker;
use magnus::rb_sys::FromRawValue;
use magnus::typed_data::DataTypeFunctions;
use magnus::TypedData;
use magnus::{prelude::*, Error as MagnusError, RClass, RModule, Ruby, Value};

use super::current;
use super::errors;
use super::fork;
use super::gvl::{self, call_via, interrupt_pending, keeping_held_jump};
use super::handoff::{self, Message};
use super::run;

/// Run `f` as one run of a Sandbox on a guest's thread, serving what it asks of
/// Ruby here, giving up the GVL while it runs when `release` says so, and
/// handing back, beside what `f` answered, what the run kept for its caller to
/// raise once it is done with the run, and how long its guest waited for the
/// caller to take the GVL. The run has ended by then, so a run the caller
/// starts before raising is a run of its own. Each wait the run makes is
/// counted on `waiting` while it waits.
///
/// `setup` builds what the guest runs inside the run, so each Ruby object it
/// pins is kept for the run.
pub(crate) fn run<R, F>(
    ruby: &Ruby,
    release: bool,
    waiting: &Arc<AtomicUsize>,
    setup: impl FnOnce() -> Result<F, MagnusError>,
) -> Result<(R, Option<run::Escape>, Delay), MagnusError>
where
    R: Send + 'static,
    F: FnOnce() -> R + Send + 'static,
{
    gvl::keep_native_thread();
    let run = run::Run::enter(ruby, waiting, release && scheduler_takes_waits(ruby))?;
    let f = setup()?;
    let (ran, gvl) = serve(ruby, release, waiting, run.state(), f)?;
    // The caller took the GVL back without checking for interrupts, so one
    // that arrived as the run ended is still pending. Settling the run calls
    // Ruby, where it would raise and be lost or panic; it is held as the run
    // holds any other, and raised again once the run settles.
    run::hold_interrupts();
    fork::tell_pitchfork_past_trust(ruby);
    Ok((ran, run.end(), gvl))
}

/// Run `f` on a guest's thread carrying the run's task and serve it until it
/// ends. Each job it hands over runs here holding the GVL, in this frame, so
/// what a callback raises or switches to never crosses the guest's frames. A
/// host with no thread for the guest raises `TrapError`, the guest not
/// started.
fn serve<R: Send + 'static>(
    ruby: &Ruby,
    release: bool,
    waiting: &Arc<AtomicUsize>,
    state: &Arc<run::RunState>,
    f: impl FnOnce() -> R + Send + 'static,
) -> Result<(R, Delay), MagnusError> {
    let ran = Arc::new(Mutex::new(None));
    let answered = ran.clone();
    let line = handoff::start(
        state.task().clone(),
        !release,
        state.pending_flag(),
        waiting.clone(),
        move || {
            let value = f();
            *answered.lock().unwrap_or_else(PoisonError::into_inner) = Some(value);
        },
    )
    .map_err(|err| errors::trap_err(ruby, format!("can't create Thread: {err}")))?;
    let caller = ruby.obj_wrap(RunCaller {
        line: line.clone(),
        fiber: run::fiber_id(),
        run: state.clone(),
        served: AtomicBool::new(false),
    });
    let ended = state.lending(&line, || run_interruptible(|| serve_line(&line)));
    caller.served.store(true, Ordering::SeqCst);
    std::hint::black_box(caller);
    if let Some(panic) = ended {
        resume_unwind(panic);
    }
    let value = ran.lock().unwrap_or_else(PoisonError::into_inner).take();
    Ok((
        value.expect("a run that ended without a panic answered"),
        line.gvl_delay(),
    ))
}

/// A run's caller as Ruby's collector sees it. It stands on the caller's stack
/// while the caller serves the run, so the collector frees it with a Fiber left
/// suspended in a callback and never resumed, and the guest then goes on
/// without its caller, every wait of it interrupted. It marks the Ruby objects
/// the run pinned, so they go with it.
#[derive(TypedData)]
#[magnus(class = "Kobako::RunCaller", free_immediately, mark, size)]
struct RunCaller {
    line: Arc<handoff::Line>,
    fiber: run::FiberId,
    run: Arc<run::RunState>,
    served: AtomicBool,
}

impl DataTypeFunctions for RunCaller {
    fn mark(&self, marker: &Marker) {
        for pinned in self.run.pinned() {
            // SAFETY: each is a live object the run pinned, unpinned only once
            // its holder lets it go.
            marker.mark(unsafe { Value::from_raw(pinned) });
        }
    }
}

impl Drop for RunCaller {
    fn drop(&mut self) {
        if !self.served.load(Ordering::SeqCst) {
            self.line.abandon();
            run::forget(self.fiber, &self.line);
        }
    }
}

/// Defines `Kobako::RunCaller` and what tells which task a Thread carries
/// out. The quantum is read here, as close to where CRuby reads its own as an
/// extension stands.
pub(crate) fn register(kobako: RModule) -> Result<(), MagnusError> {
    let ruby = Ruby::get().expect("Ruby thread");
    crate::define_wrapped::<RunCaller>(&ruby, kobako, "RunCaller")?;
    current::register(&ruby, kobako)?;
    quantum();
    Ok(())
}

/// Run `f` on the guest's own stack, as a guest block a callback calls
/// re-enters the guest where its frames stand, serving the run meanwhile.
pub(crate) fn on_guest_stack<R>(line: &handoff::Line, f: impl FnOnce() -> R) -> R {
    line.hand_guest(f, || serve_line(line))
}

/// Serve what the guest hands over until the run ends or what was handed to it
/// is answered, with the panic it ended by.
fn serve_line(line: &handoff::Line) -> Option<handoff::Panic> {
    let current = Current::get();
    let task = current.task();
    let release = !line.keeps_gvl();
    let mut gives_up = release;
    loop {
        let message = if gives_up {
            take_released(line, &current, &task)
        } else {
            take_in_turn(line, &task)
        };
        match message {
            Message::Job(job) => {
                line.take_up();
                // What Ruby delivered while the guest ran is the run's, held
                // before the callback starts, so it never lands in the
                // callback as if the callback raised it.
                keeping_held_jump(run::hold_interrupts);
                line.answer(job);
            }
            Message::Wait(true) => gives_up = true,
            Message::Wait(false) => {
                line.take_up();
                gives_up = release;
                line.begin_turn();
                line.resume();
            }
            Message::Answer(panic) | Message::Done(panic) => return panic,
        }
    }
}

/// What the guest hands over next, waited for keeping the GVL for what is left
/// of the caller's quantum, then giving it up to whichever Thread waits, as
/// CRuby's timer has a running Thread do. The mailbox is looked at once
/// before the time is judged, and nothing handed over starts the quantum
/// again, so a guest that never comes back, or one that never stops asking,
/// still lets the other Threads run.
fn take_in_turn(line: &handoff::Line, task: &Task) -> Message {
    loop {
        if let Some(message) = line.take_within(line.turn_left(quantum())) {
            return message;
        }
        yield_turn(task);
        line.begin_turn();
    }
}

/// Hand the GVL to a Thread waiting for it, then take what Ruby delivered, as
/// `rb_thread_schedule` does, which gives nothing up when no Thread waits. What
/// that raises is the run's, held, and ends the guest as an interrupt does.
fn yield_turn(task: &Task) {
    let scheduled = keeping_held_jump(|| {
        magnus::rb_sys::protect(|| {
            // SAFETY: the caller holds the GVL, which `rb_thread_schedule`
            // gives up and takes back; it raises only into this `protect`.
            unsafe { rb_sys::rb_thread_schedule() };
            rb_sys::Qnil as rb_sys::VALUE
        })
    });
    if let Err(raised) = scheduled {
        run::keep(raised);
    }
    if run::pending() {
        task.interrupt();
    }
}

/// How long a run's caller keeps the GVL while it waits for its guest: the
/// quantum CRuby gives each Thread, which Ruby 3.4 and later read from
/// `RUBY_THREAD_TIMESLICE` as the process starts.
fn quantum() -> Duration {
    static QUANTUM: OnceLock<Duration> = OnceLock::new();
    *QUANTUM.get_or_init(|| {
        let reads_timeslice = (
            rb_sys::RUBY_API_VERSION_MAJOR,
            rb_sys::RUBY_API_VERSION_MINOR,
        ) >= (3, 4);
        let set = reads_timeslice
            .then(|| std::env::var("RUBY_THREAD_TIMESLICE").ok())
            .flatten()
            .and_then(|value| timeslice_ms(&value));
        Duration::from_millis(set.unwrap_or(DEFAULT_QUANTUM_MS).into())
    })
}

/// CRuby's `thread_default_quantum_ms`.
const DEFAULT_QUANTUM_MS: u32 = 100;

/// The milliseconds `value` names as CRuby reads `RUBY_THREAD_TIMESLICE`:
/// `strtol` in any base, taken only above zero and within 32 bits.
fn timeslice_ms(value: &str) -> Option<u32> {
    extern "C" {
        fn strtol(text: *const c_char, end: *mut *mut c_char, base: c_int) -> c_long;
    }
    let text = CString::new(value).ok()?;
    // SAFETY: `text` is a NUL-terminated string alive across the call, and a
    // null `end` asks `strtol` not to say where it stopped.
    let quantum = unsafe { strtol(text.as_ptr(), ptr::null_mut(), 0) };
    u32::try_from(quantum).ok().filter(|&ms| ms > 0)
}

/// `rb_nogvl` declines to run its function while an interrupt is pending,
/// rather than raising.
const RB_NOGVL_INTR_FAIL: c_int = rb_sys::RB_NOGVL_INTR_FAIL as c_int;

/// `rb_nogvl` may hand its function to the Fiber scheduler's
/// `blocking_operation_wait`, which runs it on another thread while the Fiber
/// waits; a Ruby without the hook ignores it. Ruby 3.3's headers do not name
/// the flag, so its value is spelled here.
const RB_NOGVL_OFFLOAD_SAFE: c_int = 0x4;

/// Whether the calling Fiber's scheduler takes a wait `rb_nogvl` offers with
/// `RB_NOGVL_OFFLOAD_SAFE`, as Ruby 3.4 and later hand one to a scheduler
/// that defines `blocking_operation_wait`.
fn scheduler_takes_waits(ruby: &Ruby) -> bool {
    let offers = (
        rb_sys::RUBY_API_VERSION_MAJOR,
        rb_sys::RUBY_API_VERSION_MINOR,
    ) >= (3, 4);
    offers
        && ruby
            .class_object()
            .const_get::<_, RClass>("Fiber")
            .and_then(|fiber| fiber.funcall::<_, _, Value>("current_scheduler", ()))
            .is_ok_and(|scheduler| {
                !scheduler.is_nil()
                    && scheduler
                        .respond_to("blocking_operation_wait", true)
                        .unwrap_or(false)
            })
}

/// What a wait without the GVL hands Ruby's unblocking function.
struct Unblock<'a> {
    current: &'a Current,
    task: &'a Task,
    line: &'a handoff::Line,
}

/// Signal the run and wake the caller's wait, called by Ruby without the GVL
/// whenever it wakes the thread, or as a Fiber scheduler cancels the wait.
unsafe extern "C" fn unblock_wait(data: *mut c_void) {
    // SAFETY: `released_wait` passes its own `Unblock`, alive for the whole
    // wait Ruby calls this from.
    let unblock = unsafe { &*data.cast::<Unblock<'_>>() };
    unblock.task.signal();
    unblock.line.wake_caller();
}

/// What the guest hands over next, waited for without the GVL: within a spin
/// first, as a callback mostly comes back that soon, then in a wait a Fiber
/// scheduler may hand to another thread, so the Thread's other Fibers run while
/// the guest does.
fn take_released(line: &handoff::Line, current: &Current, task: &Task) -> Message {
    let unblock = Unblock {
        current,
        task,
        line,
    };
    loop {
        if let Some(message) = released_wait(&unblock, 0, || line.take_spinning()) {
            return message;
        }
        let waited = released_wait(&unblock, RB_NOGVL_OFFLOAD_SAFE, || line.take_until_woken());
        if let Some(message) = waited {
            return message;
        }
    }
}

/// Run `take` once without the GVL. What Ruby woke the thread for, or declined
/// to wait under, signals each wait the run meets, as a signal pending when a
/// Linux task sleeps wakes the sleep; what a Fiber scheduler raises where it
/// takes the wait over is the run's, held and ending its waits.
fn released_wait(
    unblock: &Unblock<'_>,
    flags: c_int,
    mut take: impl FnMut() -> Option<Message>,
) -> Option<Message> {
    let data = ptr::addr_of!(*unblock).cast_mut().cast::<c_void>();
    let mut released = || {
        current::releasing(unblock.current, || {
            let message = take();
            #[cfg(test)]
            if message.is_some() {
                tests::BEFORE_THE_GVL.reach();
            }
            message
        })
    };
    let mut taken = None;
    let protected = magnus::rb_sys::protect(|| {
        if run::pending() {
            unblock.task.interrupt();
        } else if interrupt_pending() {
            unblock.task.signal();
        }
        // SAFETY: `func` and `data` come from `call_via`, which keeps the
        // closure alive across the call; `unblock` outlives it, and Ruby calls
        // `unblock_wait` with it only while the wait runs.
        taken = Some(call_via(&mut released, |func, closure| unsafe {
            rb_sys::rb_nogvl(
                Some(func),
                closure,
                Some(unblock_wait),
                data,
                RB_NOGVL_INTR_FAIL | flags,
            )
        }));
        rb_sys::Qnil as rb_sys::VALUE
    });
    match (protected, taken) {
        (Ok(_), Some(Ok(message))) => message,
        // The run holds the interrupt and raises it once it ends, and the
        // waits are signalled to take it as a callback would.
        (Ok(_), _) => {
            keeping_held_jump(run::hold_interrupts);
            unblock.task.signal();
            None
        }
        (Err(raised), _) => {
            run::keep(raised);
            unblock.task.interrupt();
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use rb_sys_test_helpers::ruby_test;

    use super::*;
    use crate::testing::{self, Pause};

    /// The caller has what the guest handed over and has not yet taken the
    /// GVL back.
    pub(super) static BEFORE_THE_GVL: Pause = Pause::new();

    /// Whether a run whose guest does nothing held something for its caller.
    fn held_by_an_empty_run(ruby: &Ruby) -> bool {
        let waiting = Arc::new(AtomicUsize::new(0));
        let (_, held, _) =
            run(ruby, true, &waiting, || Ok(|| ())).expect("a run whose guest does nothing ends");
        held.is_some()
    }

    #[ruby_test]
    fn a_run_keeps_the_fiber_it_is_on_from_moving() {
        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        let waiting = Arc::new(AtomicUsize::new(0));
        let (pinned, _, _) = run(&ruby, true, &waiting, || {
            let fiber = run::fiber_id();
            let pinned = run::current_run().is_some_and(|run| run.pinned().contains(&fiber));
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
        let held = testing::interrupted_at(&ruby, &BEFORE_THE_GVL, held_by_an_empty_run)
            .and_then(bool::try_convert);
        assert_eq!(
            held.ok(),
            Some(true),
            "a Thread#raise landing after a run's guest ended and before its caller takes the \
             GVL back must be held for the caller to raise, not raised while the run settles"
        );
    }
}
