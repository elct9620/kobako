//! Giving the GVL up and taking it back, for a wait the runtime makes and for
//! what a guest asks of Ruby.
//!
//! `reenter` is how the guest's thread asks, and runs inline where the GVL is
//! already held, so a callback takes interrupts as the Host App's own mask
//! allows.
//!
//! A wait without the GVL uses `rb_thread_call_without_gvl2`, which declines
//! rather than raises, and never takes the GVL back while it waits: what Ruby
//! wakes the Thread for ends the wait, and `restarting` takes it where the
//! call was made, as Ruby has an extension do. Each direction runs its
//! closure through a `catch_unwind` trampoline, as a panic must never cross a
//! C frame.

use std::cell::Cell;
use std::os::raw::c_void;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::ptr;

use kobako_runtime::sched::{self, run_killable, Blocking, Current, Task};
use kobako_runtime::trace::{self, Key, Payload, Value as TraceValue};
use kobako_runtime::Errno;

use magnus::{Error as MagnusError, Ruby};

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
    // What Ruby wakes the Thread for meanwhile is a signal pending on its task,
    // which ends the wait for the entry that made the call to take. A run
    // already holding what ends it stops the wait as a fatal one does.
    let task = Task::current();
    let task_ptr = ptr::addr_of!(task).cast_mut().cast::<c_void>();
    // Asked while the GVL is held, as the wait cannot ask Ruby who it is.
    let current = Current::get();
    let f = Cell::new(Some(f));
    let take = || f.take().expect("a region runs its closure once");
    let mut released = || current::releasing(&current, take());
    run_killable(|| {
        let ran = call_via(&mut released, |func, data| {
            if run::pending() {
                task.interrupt();
            }
            // SAFETY: `func` and `data` come from `call_via`, which keeps the
            // closure alive across the call; `task` outlives it on this frame,
            // and Ruby calls `signal_task` with it only while the region runs.
            unsafe {
                rb_sys::rb_thread_call_without_gvl2(Some(func), data, Some(signal_task), task_ptr)
            }
        });
        match ran {
            Ok(value) => value,
            // Ruby declines to give the GVL up while it holds anything for the
            // Thread, so the wait runs with the GVL kept and ends at once, as
            // a signal pending when a Linux task sleeps ends the sleep.
            Err(_) => {
                task.signal();
                take()()
            }
        }
    })
}

/// Make `call` again each time a signal ended its wait, taking what Ruby woke
/// the Thread for in between, as Linux restarts a call once the signal that
/// woke it is handled. What Ruby raises there is raised by the entry itself,
/// as the Host App's own mask allows.
pub(crate) fn restarting<T>(
    ruby: &Ruby,
    mut call: impl FnMut() -> Result<T, Errno>,
) -> Result<Result<T, Errno>, MagnusError> {
    loop {
        match call() {
            Err(Errno::Restart) => {
                sched::exit_to_user_mode();
                keeping_held_jump(|| ruby.thread_check_ints())?;
            }
            answer => return Ok(answer),
        }
    }
}

/// Signal the Thread's task, called by Ruby without the GVL as the region's
/// unblocking function, whenever it wakes the Thread: for an exception, a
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
///
/// A guest's thread waits killable: its caller is the one Ruby wakes, and
/// interrupts the run once it holds what ends it. A Ruby Thread has nobody to
/// ask Ruby for it while it waits, so its wait is interruptible, and the entry
/// that made the call asks through `restarting`.
pub(crate) struct GvlFreeWait;

impl Blocking for GvlFreeWait {
    fn wait(&self, wait: &mut dyn FnMut()) {
        if handoff::on_guest() {
            return handoff::wait_releasing(wait);
        }
        if holds_gvl() {
            keep_native_thread();
        }
        region(holds(), || sched::interruptible(wait));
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
    Some(keeping_held_jump(f))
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
    use std::time::{Duration, Instant};

    use kobako_runtime::wait::do_poll;
    use magnus::{prelude::*, Value};
    use rb_sys_test_helpers::ruby_test;

    use super::*;
    use crate::testing;

    /// Whether the calling Thread, outside any run, has a fatal signal pending.
    fn has_a_fatal_signal_pending(_: &Ruby) -> bool {
        run_killable(|| sched::pending_fatal_signal().is_some())
    }

    #[ruby_test]
    fn a_thread_outside_a_run_is_one_task_across_giving_the_gvl_up() {
        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        let (another, own) = run_killable(|| {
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

    /// How many times a wait on time alone is made before it answers, and what
    /// it answers, each made through `restarting`.
    fn waits_made(ruby: &Ruby) -> (usize, Result<Result<Option<()>, Errno>, MagnusError>) {
        let mut made = 0;
        let answer = restarting(ruby, || {
            made += 1;
            let ends = Instant::now() + Duration::from_millis(10);
            do_poll(|| Some(ends), |_| None::<()>)
        });
        (made, answer)
    }

    // @behavior S-282
    #[ruby_test]
    fn a_wait_ruby_declines_for_what_raises_nothing_is_made_again() {
        unsafe extern "C" fn nothing(_: *mut c_void) {}

        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        // SAFETY: the job does nothing and takes no argument; triggering it
        // leaves an interrupt pending on this Thread that raises nothing, as
        // Ruby's timer asking for a turn does.
        unsafe {
            rb_sys::rb_postponed_job_trigger(rb_sys::rb_postponed_job_preregister(
                0,
                Some(nothing),
                ptr::null_mut(),
            ));
        }
        let (made, answer) = waits_made(&ruby);
        assert_eq!(
            (made, answer.ok()),
            (2, Some(Ok(None))),
            "a wait begun while Ruby holds only what raises nothing for the Thread must end \
             to be made again, and the wait made again must last until its own end"
        );
    }

    /// Whether Ruby holds an interrupt or a signal for this Thread.
    fn interrupt_pending() -> bool {
        // SAFETY: `rb_thread_interrupted` only reads the current Thread's flags.
        unsafe { rb_sys::rb_thread_interrupted(rb_sys::rb_thread_current()) != 0 }
    }

    /// Send this process the signal its trap raises for, and stand until Ruby
    /// holds it for the Thread, so the handler runs as the Thread next asks
    /// Ruby what woke it.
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
    fn what_a_trap_raises_as_a_wait_outside_a_run_begins_is_raised_by_the_call() {
        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        a_trap_that_raises_arrives();
        let (made, answer) = waits_made(&ruby);
        let _: Result<Value, _> = ruby.eval(r#"Signal.trap("USR1", "DEFAULT")"#);
        let raised = answer.err().map(|raised| raised.to_string());
        assert_eq!(
            (made, raised.is_some_and(|raised| raised.contains("late"))),
            (1, true),
            "a wait outside any run, begun as a trap whose handler raises is pending, must \
             end at once, and the call must raise what the handler raised"
        );
    }

    #[ruby_test]
    fn a_wait_without_the_gvl_carries_the_task_it_was_entered_with() {
        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        let waited_as = Current::default();
        let wait = || current::releasing(&waited_as, || Task::current().interrupt());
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
            "a wait without the GVL must go on as the task it was entered with, so an \
             interrupt of it lands on that task"
        );
    }
}
