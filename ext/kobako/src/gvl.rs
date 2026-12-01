//! A run of a Sandbox, its guest on a thread of its own while the calling Fiber
//! serves it, giving up the GVL while the guest runs when the Sandbox asks, and
//! otherwise each quantum as CRuby's Threads do.
//!
//! `run` hands the guest to its thread and serves what it asks of Ruby in this
//! frame, holding the GVL; `reenter` is how the guest's thread asks, and runs
//! inline where the GVL is already held. Ruby runs only where no guest frame
//! stands, so a raise, a trap handler, or a Fiber switch in a callback crosses
//! none, and a callback takes interrupts as the Host App's own mask allows.
//! What Ruby delivers while the guest runs is held by the run before the next
//! callback starts, or as its caller gives up its quantum; what raises stops
//! the guest, and the run raises it once it ends.
//!
//! A wait without the GVL uses `rb_thread_call_without_gvl2`, which declines
//! rather than raises. The Thread itself says it is inside such a wait, so a
//! signal handled there takes the GVL back once. Each direction runs its
//! closure through a `catch_unwind` trampoline, as a panic must never cross a
//! C frame.

use std::cell::Cell;
use std::ffi::CString;
use std::os::raw::{c_char, c_int, c_long, c_void};
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use kobako_runtime::sched::{self, run_interruptible, Blocking, Current, Task};
use kobako_runtime::trace::{self, Key, Payload, Value as TraceValue};
use kobako_runtime::Delay;

use magnus::gc::Marker;
use magnus::rb_sys::FromRawValue;
use magnus::typed_data::DataTypeFunctions;
use magnus::value::Opaque;
use magnus::TypedData;
use magnus::{prelude::*, Error as MagnusError, RClass, RModule, Ruby, Value};

use super::current;
use super::errors;
use super::escape;
use super::fork;
use super::handoff::{self, Message};

/// Keep the calling Ruby thread on the native thread it runs on, for good.
/// A run and its waits keep state in their native thread's locals across the
/// Ruby they call: whether the GVL is given up, the body `handle_interrupt`
/// yields to, and the task a wait carries out. Ruby's M:N scheduler may go on
/// with a Ruby thread on another native thread each time it takes the GVL
/// back, where those locals are another thread's. CRuby gives an extension
/// keeping such state a dedicated native thread, as Go's `LockOSThread`.
/// Ruby 3.3 has no such call.
fn keep_native_thread() {
    // SAFETY: CRuby allows the call from any Ruby thread holding the GVL, and
    // it only marks that thread's native thread as its own.
    #[cfg(ruby_gte_3_4)]
    unsafe {
        rb_sys::rb_thread_lock_native_thread();
    }
}

fn region<F, R>(release: bool, f: F) -> R
where
    F: FnOnce() -> R,
{
    if !release {
        return f();
    }
    // What Ruby wakes the thread for meanwhile signals each wait the run meets,
    // for a lock or a host-side event, which hands it to `GvlFreeWait`; what it
    // raises waits for the run to end. One landing before or after the run
    // itself, while the guest is set up or torn down, still belongs to this
    // region and goes with it.
    let task = Task::current();
    let task_ptr = ptr::addr_of!(task).cast_mut().cast::<c_void>();
    // Asked while the GVL is held, as the wait cannot ask Ruby who it is.
    let current = Current::get();
    let f = Cell::new(Some(f));
    let take = || f.take().expect("a region runs its closure once");
    let mut released = || current::releasing(&current, take());
    run_interruptible(|| {
        loop {
            let ran = call_via(&mut released, |func, data| {
                // What came before the region, which Ruby declines to start
                // under or the run's mask defers, reaches the waits as one
                // inside it does, as a signal pending when a Linux task sleeps
                // wakes the sleep.
                if escape::pending() {
                    task.interrupt();
                } else if interrupt_pending() {
                    task.signal();
                }
                // SAFETY: `func` and `data` come from `call_via`, which keeps the
                // closure alive across the call; `task` outlives it on this frame,
                // and Ruby calls `signal_task` with it only while the region runs.
                unsafe {
                    rb_sys::rb_thread_call_without_gvl2(
                        Some(func),
                        data,
                        Some(signal_task),
                        task_ptr,
                    )
                }
            });
            match ran {
                Ok(value) => return value,
                // A run holds the interrupt and raises it once back in Ruby.
                // One its mask defers stays queued, so the waits are signalled
                // to take it as a callback would.
                Err(_) if escape::is_in_run() => {
                    keeping_held_jump(escape::hold_interrupts);
                    task.signal();
                }
                // Outside a run nothing would raise a held interrupt, so it
                // stays with Ruby, which raises it as this call returns; the
                // wait runs with the GVL kept and ends at once, interrupted.
                Err(_) if interrupt_pending() || raised_taking_a_turn() => {
                    task.interrupt();
                    return take()();
                }
                // Ruby declined for what raises nothing, as its timer asking
                // the Thread to give its turn up, which it has now done.
                Err(_) => {}
            }
        }
    })
}

/// Take what Ruby holds for the Thread while none of it raises, as its timer
/// asking the Thread to give its turn up, and answer whether something raised
/// after all, as a trap handler running just then may. Outside a run nothing
/// holds what was raised, so another Thread raises it into this one again,
/// where it stays with Ruby as one pending all along.
fn raised_taking_a_turn() -> bool {
    let ruby = Ruby::get().expect("a Thread Ruby declined to wait under holds the GVL");
    let Err(raised) = ruby.thread_check_ints() else {
        return false;
    };
    if let Some(exception) = raised.value() {
        let thread = Opaque::from(ruby.thread_current());
        let exception = Opaque::from(exception);
        ruby.thread_create_from_fn(move |ruby| {
            ruby.get_inner(thread)
                .funcall::<_, _, Value>("raise", (ruby.get_inner(exception),))
        });
    }
    true
}

/// Whether Ruby holds an interrupt or a signal for this thread, deferred or
/// not, asked without running it.
fn interrupt_pending() -> bool {
    // SAFETY: `rb_thread_interrupted` only reads the current thread's flags,
    // which Ruby allows even without the GVL.
    unsafe { rb_sys::rb_thread_interrupted(rb_sys::rb_thread_current()) != 0 }
}

/// Signal the thread's run, called by Ruby without the GVL as the region's
/// unblocking function, whenever it wakes the thread: for an exception, a
/// trap, or `Thread#wakeup`, which only the GVL tells apart.
unsafe extern "C" fn signal_task(task: *mut c_void) {
    // SAFETY: `region` passes its own `Task`, alive for the whole region
    // Ruby calls this from.
    let task = unsafe { &*task.cast::<Task>() };
    task.signal();
}

/// Whether this thread holds the GVL: outside any released region, or
/// inside a dispatch that re-acquired it.
fn holds() -> bool {
    !current::is_released()
}

/// A thread waits for a lock or a host-side event without the GVL, so an
/// owner asking a Filesystem written in Ruby, or a mount's block, can take
/// the GVL and finish, and other Threads run while the guest sleeps.
pub(crate) struct GvlFreeWait;

impl Blocking for GvlFreeWait {
    fn wait(&self, wait: &mut dyn FnMut()) {
        if handoff::on_guest() {
            return handoff::wait_releasing(wait);
        }
        if holds_gvl() {
            keep_native_thread();
        }
        if !(holds() && escape::is_in_run()) {
            return region(holds(), wait);
        }
        // A run keeping the GVL defers interrupts across its wait, so taking
        // the GVL back to handle a signal never raises where it gives the GVL
        // up again.
        let ruby = Ruby::get().expect("a Thread keeping the GVL holds it");
        let (_, raised) = handle_interrupt(&ruby, "never", || region(true, wait));
        if let Err(error) = raised {
            escape::keep(error);
        }
    }

    /// Take what Ruby woke the thread for, as a callback takes it; one that
    /// raises ends the run's waits, and the run raises it once it ends.
    /// Outside a run nothing would raise it, so it stays with Ruby and ends the
    /// wait at once.
    fn handle_signal(&self) {
        if handoff::on_guest() {
            handoff::on_caller(|| self.handle_signal());
            return;
        }
        if escape::is_in_run() {
            reenter(escape::hold_interrupts);
        }
        if !escape::is_in_run() || escape::pending() {
            Task::current().interrupt();
        }
    }

    fn current(&self) -> Option<Current> {
        current::task()
    }
}

/// Whether the calling thread holds the GVL: a Ruby thread outside any region
/// of this module, where alone a Ruby thread gives it up.
pub(crate) fn holds_gvl() -> bool {
    // SAFETY: `ruby_native_thread_p` only asks whether the calling thread is
    // Ruby's, on any thread.
    !handoff::on_guest() && unsafe { rb_sys::ruby_native_thread_p() } != 0 && holds()
}

/// Run `f` as `reenter` does, recorded as a span named `name` from the call
/// to its answer, as Linux traces a FUSE request from its send to its end:
/// `entry` says what was asked, and `exit` what `f` answered. A caller gone
/// leaves the span to close as forced with the run.
pub(crate) fn callback<R>(
    name: &'static str,
    entry: &Payload,
    f: impl FnOnce() -> R,
    exit: impl FnOnce(&R) -> Vec<(Key, TraceValue)>,
) -> Option<R> {
    let span =
        trace::recorder().and_then(|recorder| Some((recorder.entry(name, None, entry)?, recorder)));
    let answer = reenter(f);
    if let (Some((id, recorder)), Some(answer)) = (span, &answer) {
        recorder.exit(id, &exit(answer));
    }
    answer
}

/// Run `f`, which calls Ruby, holding the GVL: on the run's caller when a
/// guest's thread asks, inline when the GVL is already held. `None` when the
/// run's caller is gone, as a Fiber left suspended in a callback and collected
/// is, so nothing of Ruby is reached.
pub(crate) fn reenter<F, R>(f: F) -> Option<R>
where
    F: FnOnce() -> R,
{
    // The callback is the Host App's code, so the run pauses while its
    // caller answers it.
    if handoff::on_guest() {
        return sched::pause(|| handoff::on_caller(|| reenter(f))).flatten();
    }
    if holds() {
        return Some(keeping_held_jump(f));
    }
    // Ruby checks for interrupts as it gives the GVL back on the way out, and
    // raising there would jump over every Rust frame of the run. A wait inside
    // a run masks them (`GvlFreeWait`), so the callback alone takes them as
    // they come.
    let run_callback = |f: F| {
        let ruby = Ruby::get().expect("a thread back in Ruby holds the GVL");
        let (value, raised) = keeping_held_jump(|| handle_interrupt(&ruby, "immediate", f));
        if let Err(error) = raised {
            escape::keep(error);
        }
        value.expect("a callback run under handle_interrupt returns")
    };
    // SAFETY: `func` and `data` come from `call_via`, which keeps the
    // closure alive across the call, and this thread is a Ruby thread
    // inside a region that released the GVL, as the call requires.
    let ran = current::retaking(|| {
        call_via(
            || run_callback(f),
            |func, data| unsafe { rb_sys::rb_thread_call_with_gvl(Some(func), data) },
        )
    });
    Some(
        ran.ok()
            .expect("rb_thread_call_with_gvl always runs its function"),
    )
}

/// Run `f`, which calls Ruby, so a `throw` the run holds keeps its target.
fn keeping_held_jump<F, R>(f: F) -> R
where
    F: FnOnce() -> R,
{
    if !escape::pending() {
        return f();
    }
    keeping_jump(f)
}

/// Run `f`, which calls Ruby, so a `throw` under way keeps its target.
/// CRuby keeps where a `throw` goes on the Fiber rather than in anything
/// `escape` can hold, and a `catch` completing inside `f` clears it;
/// `rb_ensure` puts it back after running its ensure function, which is `f`.
pub(crate) fn keeping_jump<F, R>(f: F) -> R
where
    F: FnOnce() -> R,
{
    /// The body `rb_ensure` runs before `f`, which does nothing.
    unsafe extern "C" fn nothing(_: rb_sys::VALUE) -> rb_sys::VALUE {
        rb_sys::Qnil as rb_sys::VALUE
    }

    /// `trampoline`, taking its `GvlCtx` as the `VALUE` `rb_ensure` passes.
    unsafe extern "C" fn ensure<F, R>(data: rb_sys::VALUE) -> rb_sys::VALUE
    where
        F: FnOnce() -> R,
    {
        // SAFETY: `data` is the `GvlCtx<F, R>` `call_via` handed over.
        unsafe { trampoline::<F, R>(data as *mut c_void) as rb_sys::VALUE }
    }

    // SAFETY: `data` comes from `call_via`, which keeps the closure alive
    // across the call; `ensure` runs it once, under `catch_unwind`.
    call_via(f, |_, data| unsafe {
        rb_sys::rb_ensure(
            Some(nothing),
            rb_sys::Qnil as rb_sys::VALUE,
            Some(ensure::<F, R>),
            data as rb_sys::VALUE,
        );
        ptr::null_mut()
    })
    .ok()
    .expect("rb_ensure always runs its ensure function")
}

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
) -> Result<(R, Option<escape::Escape>, Delay), MagnusError>
where
    R: Send + 'static,
    F: FnOnce() -> R + Send + 'static,
{
    keep_native_thread();
    let run = escape::Run::enter(ruby, waiting, release && scheduler_takes_waits(ruby))?;
    let f = setup()?;
    let (ran, gvl) = serve(ruby, release, waiting, run.state(), f)?;
    // The caller took the GVL back without checking for interrupts, so one
    // that arrived as the run ended is still pending. Settling the run calls
    // Ruby, where it would raise and be lost or panic; it is held as the run
    // holds any other, and raised again once the run settles.
    escape::hold_interrupts();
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
    state: &Arc<escape::RunState>,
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
        fiber: escape::fiber_id(),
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
    fiber: escape::FiberId,
    run: Arc<escape::RunState>,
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
            escape::forget(self.fiber, &self.line);
        }
    }
}

/// Defines `Kobako::RunCaller`. The quantum is read here, as close to where
/// CRuby reads its own as an extension stands.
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
                keeping_held_jump(escape::hold_interrupts);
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
        escape::keep(raised);
    }
    if escape::pending() {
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
        if escape::pending() {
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
            keeping_held_jump(escape::hold_interrupts);
            unblock.task.signal();
            None
        }
        (Err(raised), _) => {
            escape::keep(raised);
            unblock.task.interrupt();
            None
        }
    }
}

/// `Thread.handle_interrupt(Object => timing) { f }`: what `f` returned, if it
/// ran to its end, and what the call raised, as one deferred interrupt comes
/// as the mask is lifted.
fn handle_interrupt<R>(
    ruby: &Ruby,
    timing: &str,
    f: impl FnOnce() -> R,
) -> (Option<R>, Result<(), MagnusError>) {
    /// The body lent to the block for the length of the call.
    #[derive(Clone, Copy)]
    struct Body(*mut (dyn FnMut() + 'static));

    // SAFETY: the block runs the body on the Thread that lent it, inside the
    // call that lends it.
    unsafe impl Send for Body {}

    let mut f = Some(f);
    let mut value = None;
    let mut body = || value = f.take().map(|f| f());
    let body: &mut dyn FnMut() = &mut body;
    // SAFETY: only the lifetime is erased; the body is taken back below
    // before it goes out of scope, so a block kept past the call runs nothing.
    let body: *mut (dyn FnMut() + 'static) = unsafe { std::mem::transmute(body) };
    let lent = Arc::new(Mutex::new(Some(Body(body))));
    let block = ruby.proc_from_fn({
        let lent = lent.clone();
        move |ruby, _args, _block| {
            let body = *lent.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(Body(body)) = body {
                // SAFETY: see `Body`.
                unsafe { (*body)() };
            }
            ruby.qnil().as_value()
        }
    });
    let mask = ruby.hash_new();
    let raised = mask
        .aset(ruby.class_object(), ruby.to_symbol(timing))
        .and_then(|()| {
            ruby.class_thread()
                .funcall_with_block::<_, _, Value>("handle_interrupt", (mask,), block)
                .map(|_| ())
        });
    *lent.lock().unwrap_or_else(PoisonError::into_inner) = None;
    (value, raised)
}

struct GvlCtx<F, R> {
    f: Option<F>,
    result: Option<std::thread::Result<R>>,
}

/// Runs the closure under `catch_unwind`, so a panic is captured here rather
/// than unwinding across the C frame.
unsafe extern "C" fn trampoline<F, R>(data: *mut c_void) -> *mut c_void
where
    F: FnOnce() -> R,
{
    // SAFETY: `call_via` passes its own `GvlCtx<F, R>`, borrowed by nothing
    // else for the length of the call.
    let ctx = unsafe { &mut *data.cast::<GvlCtx<F, R>>() };
    let f = ctx.f.take().expect("gvl trampoline runs its closure once");
    ctx.result = Some(catch_unwind(AssertUnwindSafe(f)));
    ptr::null_mut()
}

/// Run `f` through `invoke`, or hand it back when Ruby ran nothing because an
/// interrupt is pending, as `rb_thread_call_without_gvl2` does.
fn call_via<F, R>(
    f: F,
    mut invoke: impl FnMut(unsafe extern "C" fn(*mut c_void) -> *mut c_void, *mut c_void) -> *mut c_void,
) -> Result<R, F>
where
    F: FnOnce() -> R,
{
    let mut ctx = GvlCtx::<F, R> {
        f: Some(f),
        result: None,
    };
    invoke(trampoline::<F, R>, ptr::addr_of_mut!(ctx).cast::<c_void>());
    match ctx.result.take() {
        Some(Ok(value)) => Ok(value),
        Some(Err(payload)) => resume_unwind(payload),
        None => Err(ctx.f.take().expect("a declined call keeps its closure")),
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

    /// Whether the calling Thread, outside any run, has a fatal signal pending.
    fn has_a_fatal_signal_pending(_: &Ruby) -> bool {
        run_interruptible(|| sched::pending_fatal_signal().is_some())
    }

    #[ruby_test]
    fn a_thread_outside_a_run_is_one_task_across_giving_the_gvl_up() {
        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        let (another, own) = run_interruptible(|| {
            Task::current().interrupt();
            let another = ruby
                .thread_create_from_fn(has_a_fatal_signal_pending)
                .funcall("value", ())
                .and_then(bool::try_convert);
            testing::leave_the_gvl();
            (another.ok(), sched::pending_fatal_signal().is_some())
        });
        assert_eq!(
            (another, own),
            (Some(false), true),
            "a Thread interrupted outside any run must still be the interrupted one once it \
             gave the GVL up and took it back, and another Thread must not be"
        );
    }

    // @behavior S-282
    #[ruby_test]
    fn a_wait_outside_a_run_goes_on_past_what_ruby_holds_that_raises_nothing() {
        unsafe extern "C" fn nothing(_: *mut c_void) {}

        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        let mut waited = false;
        let interrupted = run_interruptible(|| {
            // SAFETY: the job does nothing and takes no argument; triggering
            // it leaves an interrupt pending on this Thread that raises
            // nothing, as Ruby's timer asking for a turn does.
            unsafe {
                rb_sys::rb_postponed_job_trigger(rb_sys::rb_postponed_job_preregister(
                    0,
                    Some(nothing),
                    ptr::null_mut(),
                ));
            }
            region(true, || waited = true);
            sched::pending_fatal_signal()
        });
        assert_eq!(
            (waited, interrupted),
            (true, None),
            "a wait outside any run, begun while Ruby holds only what raises nothing for the \
             Thread, must wait without the GVL and not end interrupted"
        );
    }

    #[ruby_test]
    fn a_wait_without_the_gvl_carries_its_task_after_taking_the_gvl_back() {
        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        let waited_as = Current::default();
        let wait = || {
            current::releasing(&waited_as, || {
                reenter(|| ());
                Task::current().interrupt();
            })
        };
        // SAFETY: `func` and `data` come from `call_via`, which keeps the
        // closure alive across the call, on a Thread holding the GVL.
        let waited = call_via(wait, |func, data| unsafe {
            rb_sys::rb_thread_call_without_gvl2(Some(func), data, None, ptr::null_mut())
        });
        let reached = waited_as.clone();
        let interrupted = std::thread::spawn(move || reached.carry(sched::pending_fatal_signal))
            .join()
            .expect("a thread reading a task's signal ends");
        assert_eq!(
            (waited.is_ok(), interrupted),
            (true, Some(sched::FatalSignal::Interrupt)),
            "a wait without the GVL that took the GVL back for a callback must go on as the \
             task it was entered with, so an interrupt of it lands on that task"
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
