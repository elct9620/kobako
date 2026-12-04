//! Giving the GVL up and taking it back, for what a guest asks of Ruby and
//! for a Thread that sleeps on a parker of its own.
//!
//! What the guest asks of Ruby is traced as a span here, as its answer
//! crosses back: `reenter_as_span` for any call, and `ask_policy` for a
//! policy, which allows on a truthy answer and refuses on what it raises.
//!
//! `reenter` is how the guest's thread asks, and runs inline where the GVL is
//! already held, so a callback takes interrupts as the Host App's own mask
//! allows.
//!
//! `region` gives the GVL up through `rb_thread_call_without_gvl2`, which
//! declines rather than raises, and never takes the GVL back while it
//! sleeps: what Ruby wakes the Thread for ends the sleep, and `restart_call`
//! takes it where the call was made, as Ruby has an extension do. Each
//! direction runs its closure through a `catch_unwind` trampoline, as a panic
//! must never cross a C frame.

use std::os::raw::c_void;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::ptr;

use kobako_runtime::dispatch::Exception;
use kobako_runtime::sched::{self, Task, ThreadParker};
use kobako_runtime::trace::{self, Key, Payload, Value as TraceValue, EXCEPTION};
use kobako_runtime::Errno;

use magnus::{prelude::*, Error as MagnusError, Ruby, Value};

use super::current;
use super::handoff;
use super::run;
use super::runtime::exception_of;

/// What Ruby's unblocking function reaches while a region sleeps.
struct Sleeper<'a> {
    /// The task a wake of Ruby's is a signal pending on, for a wait of the
    /// runtime's.
    task: Option<&'a Task>,
    parker: &'a dyn ThreadParker,
}

/// Run `sleep`, which sleeps on `parker`, with the GVL given up, so an owner
/// asking a Filesystem written in Ruby, or a mount's block, can take the GVL
/// and finish. What Ruby wakes the Thread for ends the sleep, and is a signal
/// pending on `task` where the sleep is a wait of the runtime's. Ruby
/// declines to give the GVL up while it holds anything for the Thread, so the
/// sleep ends before it began, as a signal pending when a Linux task sleeps
/// ends the sleep.
///
/// Where `offload` says so, Ruby may hand the sleep to a Fiber scheduler's
/// `blocking_operation_wait`, which runs it on another thread while the
/// Fiber waits, so the Thread's other Fibers run meanwhile; what the
/// scheduler raises where it takes the sleep over is answered.
pub(crate) fn region(
    task: Option<&Task>,
    parker: &dyn ThreadParker,
    offload: bool,
    sleep: impl FnOnce(),
) -> Result<(), MagnusError> {
    let sleeper = Sleeper { task, parker };
    let data = ptr::addr_of!(sleeper).cast_mut().cast::<c_void>();
    let flags = RB_NOGVL_INTR_FAIL | if offload { RB_NOGVL_OFFLOAD_SAFE } else { 0 };
    let mut slept = false;
    let entered = magnus::rb_sys::protect(|| {
        // SAFETY: `func` and `closure` come from `call_via`, which keeps the
        // closure alive across the call; `sleeper` outlives it on this frame,
        // and Ruby calls `wake_sleeper` with it only while the region runs.
        // What Ruby raises lands in this `protect`.
        slept = call_via(sleep, |func, closure| unsafe {
            rb_sys::rb_nogvl(Some(func), closure, Some(wake_sleeper), data, flags)
        })
        .is_ok();
        rb_sys::Qnil as rb_sys::VALUE
    });
    if !slept {
        if let Some(task) = task {
            task.signal();
        }
    }
    entered.map(drop)
}

/// `rb_nogvl` declines to run its function while Ruby holds anything for the
/// Thread, rather than raising.
const RB_NOGVL_INTR_FAIL: std::os::raw::c_int = rb_sys::RB_NOGVL_INTR_FAIL as std::os::raw::c_int;

/// `rb_nogvl` may hand its function to the Fiber scheduler's
/// `blocking_operation_wait`; a Ruby without the hook ignores it. Ruby 3.3's
/// headers do not name the flag, so its value is spelled here.
const RB_NOGVL_OFFLOAD_SAFE: std::os::raw::c_int = 0x4;

/// Make `call` again each time a signal ended its wait, taking what Ruby woke
/// the Thread for in between, as Linux restarts a call once the signal that
/// woke it is handled. What Ruby raised into a wait of the call, or raises
/// there, is raised by the entry itself, as the Host App's own mask allows,
/// though the call answered as it was raised.
pub(crate) fn restart_call<T>(
    ruby: &Ruby,
    mut call: impl FnMut() -> Result<T, Errno>,
) -> Result<Result<T, Errno>, MagnusError> {
    loop {
        let answer = call();
        let restart = matches!(answer, Err(Errno::Restart));
        if restart {
            sched::exit_to_user_mode();
        }
        if let Some(raised) = current::take_held() {
            return Err(raised);
        }
        if !restart {
            return Ok(answer);
        }
        keep_held_jump(|| ruby.thread_check_ints())?;
    }
}

/// End the region's sleep, called by Ruby without the GVL as its unblocking
/// function, whenever it wakes the Thread: for an exception, a trap, or
/// `Thread#wakeup`, which only the GVL tells apart.
unsafe extern "C" fn wake_sleeper(sleeper: *mut c_void) {
    // SAFETY: `region` passes its own `Sleeper`, alive for the whole region
    // Ruby calls this from.
    let sleeper = unsafe { &*sleeper.cast::<Sleeper<'_>>() };
    if let Some(task) = sleeper.task {
        task.signal();
    }
    sleeper.parker.unpark();
}

/// Ask a Host App's policy what `call` hands it, recorded as `reenter_as_span`
/// records a span named `name`. A policy that raises refuses, so the guest's
/// call fails and its script goes on; the span keeps what it raised, and
/// anything but a `StandardError` is held for the host.
pub(crate) fn ask_policy(
    name: &'static str,
    entry: &Payload,
    call: impl FnOnce(&Ruby) -> Result<Value, MagnusError>,
) -> bool {
    let called = || {
        let ruby = Ruby::get().expect("Ruby handle unavailable in a policy");
        call(&ruby)
            .map(|answer| answer.to_bool())
            .map_err(|error| hold_raised(&ruby, error))
    };
    let answered = reenter_as_span(name, entry, called, |answered| {
        let allowed = (
            Key::Borrowed("allowed"),
            TraceValue::Bool(matches!(answered, Ok(true))),
        );
        match answered {
            Err(Some(raised)) => vec![allowed, (EXCEPTION, TraceValue::from(raised))],
            _ => vec![allowed],
        }
    });
    matches!(answered, Some(Ok(true)))
}

/// What a callback raised, as its span records it, holding anything but a
/// `StandardError` for the host; a throw records nothing.
pub(crate) fn hold_raised(ruby: &Ruby, error: MagnusError) -> Option<Exception> {
    let raised = exception_of(ruby, &error);
    let _ = run::hold(ruby, error);
    raised
}

/// Run `f` as `reenter` does, recorded as a span named `name` from the call
/// to its answer, as Linux traces a FUSE request from its send to its end:
/// `entry` says what was asked, and `exit` what `f` answered. A call that
/// ends the run closes with what the run holds, as the root records it: its
/// exception, or as forced for what is no exception. A caller gone leaves
/// the span to close as forced with the run.
pub(crate) fn reenter_as_span<R>(
    name: &'static str,
    entry: &Payload,
    f: impl FnOnce() -> R,
    exit: impl FnOnce(&R) -> Vec<(Key, TraceValue)>,
) -> Option<R> {
    let span =
        trace::recorder().and_then(|recorder| Some((recorder.enter(name, None, entry)?, recorder)));
    let answered = reenter(|| {
        let held_before = run::pending();
        let answer = f();
        let ending = (!held_before)
            .then(|| {
                let ruby = Ruby::get().expect("Ruby handle unavailable in a callback");
                run::peek_held(|error| exception_of(&ruby, error))
            })
            .flatten();
        (answer, ending)
    });
    if let (Some((id, recorder)), Some((answer, ending))) = (span, &answered) {
        match ending {
            None => recorder.exit(id, &exit(answer)),
            Some(Some(held)) => {
                recorder.record(id, &exit(answer));
                recorder.exit(id, &[(EXCEPTION, TraceValue::from(held))]);
            }
            Some(None) => recorder.exit(id, &trace::FORCED_EXIT),
        }
    }
    answered.map(|(answer, _)| answer)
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
    Some(keep_held_jump(f))
}

/// Run `f`, which calls Ruby, so a `throw` the run holds keeps its target.
pub(super) fn keep_held_jump<F, R>(f: F) -> R
where
    F: FnOnce() -> R,
{
    if !run::pending() {
        return f();
    }
    keep_jump(f)
}

/// Run `f`, which calls Ruby, so a `throw` under way keeps its target.
/// CRuby keeps where a `throw` goes on the Fiber rather than in anything
/// a run can hold, and a `catch` completing inside `f` clears it;
/// `rb_ensure` puts it back after running its ensure function, which is `f`.
pub(crate) fn keep_jump<F, R>(f: F) -> R
where
    F: FnOnce() -> R,
{
    /// The body `rb_ensure` runs before `f`, which does nothing.
    unsafe extern "C" fn do_nothing(_: rb_sys::VALUE) -> rb_sys::VALUE {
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
            Some(do_nothing),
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
    use rb_sys_test_helpers::ruby_test;

    use super::*;
    use crate::testing;

    /// Whether the calling Thread, outside any run, has a fatal signal pending.
    fn has_a_fatal_signal_pending(_: &Ruby) -> bool {
        sched::run_syscall(|| sched::fatal_signal().is_some())
    }

    #[ruby_test]
    fn a_thread_outside_a_run_is_one_task_across_giving_the_gvl_up() {
        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        let (another, own) = sched::run_syscall(|| {
            Task::current().interrupt();
            let another = ruby
                .thread_create_from_fn(has_a_fatal_signal_pending)
                .funcall("value", ())
                .and_then(bool::try_convert);
            testing::leave_the_gvl();
            (another.ok(), sched::fatal_signal().is_some())
        });
        assert_eq!(
            (another, own),
            (Some(false), true),
            "a Thread interrupted outside any run must still be the interrupted one once it \
             gave the GVL up and took it back, and another Thread must not be"
        );
    }

    /// How many times a wait on time alone is made before it answers, and what
    /// it answers, each made through `restart_call`.
    fn waits_made(ruby: &Ruby) -> (usize, Result<Result<Option<()>, Errno>, MagnusError>) {
        let mut made = 0;
        let answer = restart_call(ruby, || {
            made += 1;
            let ends = Instant::now() + Duration::from_millis(10);
            do_poll(|| Some(ends), |_| None::<()>)
        });
        (made, answer)
    }

    /// Leave an interrupt pending on this Thread that raises nothing, as
    /// Ruby's timer asking for a turn does.
    fn what_raises_nothing_is_pending() {
        unsafe extern "C" fn do_nothing(_: *mut c_void) {}

        // SAFETY: the job does nothing and takes no argument.
        unsafe {
            rb_sys::rb_postponed_job_trigger(rb_sys::rb_postponed_job_preregister(
                0,
                Some(do_nothing),
                ptr::null_mut(),
            ));
        }
    }

    // @behavior S-282
    #[ruby_test]
    fn a_wait_begun_with_what_raises_nothing_pending_lasts_until_its_own_end() {
        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        what_raises_nothing_is_pending();
        let started = Instant::now();
        let (_, answer) = waits_made(&ruby);
        assert_eq!(
            (answer.ok(), started.elapsed() >= Duration::from_millis(10)),
            (Some(Ok(None)), true),
            "a wait begun while Ruby holds only what raises nothing for the Thread must go on \
             until its own end, and answer as a wait nothing woke"
        );
    }

    #[ruby_test]
    fn a_sleep_ruby_declines_to_give_the_gvl_up_for_is_a_signal_on_its_task() {
        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        let (slept, signalled) = sched::run_syscall(|| {
            what_raises_nothing_is_pending();
            let task = Task::current();
            let parker = sched::own_parker();
            let mut slept = false;
            let _ = region(Some(&task), parker.as_ref(), false, || slept = true);
            let ends = Instant::now() + Duration::from_millis(10);
            (slept, do_poll(|| Some(ends), |_| None::<()>))
        });
        let _ = ruby.thread_check_ints();
        assert_eq!(
            (slept, signalled),
            (false, Err(Errno::Restart)),
            "a sleep begun while Ruby holds something for the Thread must not begin, so the \
             wait it belongs to ends for its entry to ask Ruby"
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
}
