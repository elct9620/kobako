//! Giving the GVL up and taking it back, for a wait the runtime makes and for
//! what a guest asks of Ruby.
//!
//! `reenter` is how the guest's thread asks, and runs inline where the GVL is
//! already held, so a callback takes interrupts as the Host App's own mask
//! allows.
//!
//! A wait without the GVL uses `rb_thread_call_without_gvl2`, which declines
//! rather than raises. The Thread itself says it is inside such a wait, so a
//! signal handled there takes the GVL back once. Each direction runs its
//! closure through a `catch_unwind` trampoline, as a panic must never cross a
//! C frame.

use std::cell::Cell;
use std::os::raw::c_void;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::ptr;
use std::sync::{Arc, Mutex, PoisonError};

use kobako_runtime::sched::{self, run_interruptible, Blocking, Current, Task};
use kobako_runtime::trace::{self, Key, Payload, Value as TraceValue};

use magnus::value::Opaque;
use magnus::{prelude::*, Error as MagnusError, Ruby, Value};

use super::current;
use super::handoff;
use super::run;

/// Keep the calling Ruby thread on the native thread it runs on, for good, as
/// Go's `LockOSThread` does. Nothing a run keeps needs it, as a Thread carries
/// its task wherever Ruby goes on with it. It keeps the Thread off Ruby's M:N
/// scheduler, which itself fails a process whose Threads give the GVL up for
/// a run: Ruby 4.0 crashes as it exits about one time in twenty, and Ruby 3.4
/// crashes or stops for good a few times in a thousand. Ruby 3.3 has no such
/// call.
pub(super) fn keep_native_thread() {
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
                if run::pending() {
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
                Err(_) if run::is_in_run() => {
                    keeping_held_jump(run::hold_interrupts);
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
    #[cfg(test)]
    tests::as_ruby_declines();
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
pub(super) fn interrupt_pending() -> bool {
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
        if !(holds() && run::is_in_run()) {
            return region(holds(), wait);
        }
        // A run keeping the GVL defers interrupts across its wait, so taking
        // the GVL back to handle a signal never raises where it gives the GVL
        // up again.
        let ruby = Ruby::get().expect("a Thread keeping the GVL holds it");
        let (_, raised) = handle_interrupt(&ruby, "never", || region(true, wait));
        if let Err(error) = raised {
            run::keep(error);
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
        if run::is_in_run() {
            reenter(run::hold_interrupts);
        }
        if !run::is_in_run() || run::pending() {
            Task::current().interrupt();
        }
    }

    fn current(&self) -> Option<Current> {
        current::task()
    }
}

/// Whether the calling thread holds the GVL: a Ruby thread outside any
/// stretch this extension spends without it.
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
            run::keep(error);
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
pub(super) fn keeping_held_jump<F, R>(f: F) -> R
where
    F: FnOnce() -> R,
{
    if !run::pending() {
        return f();
    }
    keeping_jump(f)
}

/// Run `f`, which calls Ruby, so a `throw` under way keeps its target.
/// CRuby keeps where a `throw` goes on the Fiber rather than in anything
/// a run can hold, and a `catch` completing inside `f` clears it;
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
pub(super) fn call_via<F, R>(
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
    use crate::testing;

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

    /// What a test has happen once Ruby declined a wait for what raises
    /// nothing and before the Thread takes its turn, once.
    static AS_RUBY_DECLINES: Mutex<Option<fn()>> = Mutex::new(None);

    pub(super) fn as_ruby_declines() {
        let happens = AS_RUBY_DECLINES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(happens) = happens {
            happens();
        }
    }

    /// Send this process the signal its trap raises for, and stand until Ruby
    /// holds it for the Thread, so the handler runs as the Thread takes its
    /// turn.
    fn a_trap_that_raises_arrives() {
        extern "C" {
            fn kill(pid: std::os::raw::c_int, signal: std::os::raw::c_int) -> std::os::raw::c_int;
            fn getpid() -> std::os::raw::c_int;
        }
        let ruby = Ruby::get().unwrap();
        let signal: i32 = ruby
            .eval(r#"Signal.trap("USR1") { raise "late" }; Signal.list.fetch("USR1")"#)
            .expect("a trap is set");
        // SAFETY: the signal goes to this process, whose trap for it is set.
        unsafe { kill(getpid(), signal) };
        let ends = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !interrupt_pending() {
            assert!(
                std::time::Instant::now() < ends,
                "Ruby never held the signal for the Thread"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    // @behavior S-217
    #[ruby_test]
    fn what_a_trap_raises_as_a_wait_outside_a_run_begins_stays_with_the_thread() {
        unsafe extern "C" fn nothing(_: *mut c_void) {}

        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        *AS_RUBY_DECLINES
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(a_trap_that_raises_arrives);
        let interrupted = run_interruptible(|| {
            // SAFETY: as in the test of a wait that goes on; the job leaves
            // pending what raises nothing, so Ruby declines the wait.
            unsafe {
                rb_sys::rb_postponed_job_trigger(rb_sys::rb_postponed_job_preregister(
                    0,
                    Some(nothing),
                    ptr::null_mut(),
                ));
            }
            region(true, || ());
            sched::pending_fatal_signal().is_some()
        });
        // Below the harness's own limit, so a miss fails here with its reason.
        let raised_again = (0..3_000).any(|_| {
            ruby.thread_sleep(std::time::Duration::from_millis(1))
                .is_err()
        });
        let _: Result<Value, _> = ruby.eval(r#"Signal.trap("USR1", "DEFAULT")"#);
        assert_eq!(
            (interrupted, raised_again),
            (true, true),
            "a wait outside any run, begun as a trap handler raises, must end interrupted, and \
             what the handler raised must still be raised into the Thread afterwards"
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
}
