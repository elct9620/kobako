//! Giving the GVL up and taking it back, for what a guest asks of Ruby and
//! for a `Thread` that sleeps on a parker of its own.
//!
//! What the guest asks of Ruby is traced as a span here, as its answer
//! crosses back: `reenter_as_span` for any call, and `ask_policy` for a
//! policy, which allows on a truthy answer and refuses on what it raises.
//!
//! `reenter` is how the guest's thread asks, and runs inline where the GVL is
//! already held, so a callback takes interrupts as the host app's own mask
//! allows.
//!
//! `without_gvl` gives the GVL up through `rb_thread_call_without_gvl2`, which
//! declines rather than raises, and never takes the GVL back while it
//! sleeps: what Ruby wakes the `Thread` for ends the sleep, and `restart_call`
//! takes it where the call was made, as Ruby has an extension do. Each
//! direction runs its closure through a `catch_unwind` trampoline, as a panic
//! must never cross a C frame.

use std::os::raw::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::ptr;

use kobako_runtime::Errno;
use kobako_runtime::dispatch::Exception;
use kobako_runtime::sched::{self, Task, ThreadParker};
use kobako_runtime::trace::{EXCEPTION, Key, Payload, Span, Value as TraceValue};

use magnus::{Error as MagnusError, Ruby, Value, error::ErrorType, prelude::*};

use super::current;
use super::handoff;
use super::run;
use super::runtime::exception_of;

/// What Ruby's unblocking function reaches while a sleep runs without the GVL.
struct Sleeper<'a> {
    /// The task a wake of Ruby's is a signal pending on, for a wait of the
    /// runtime's.
    task: Option<&'a Task>,
    parker: &'a dyn ThreadParker,
}

/// Run `sleep`, which sleeps on `parker`, with the GVL given up, so an owner
/// asking a Filesystem written in Ruby, or a mount's block, can take the GVL
/// and finish. What Ruby wakes the `Thread` for ends the sleep, and is a signal
/// pending on `task` where the sleep is a wait of the runtime's. Ruby
/// declines to give the GVL up while it holds anything for the `Thread`, so the
/// sleep ends before it began, as a signal pending when a Linux task sleeps
/// ends the sleep.
///
/// Where `offload` says so, Ruby may hand the sleep to a `Fiber` scheduler's
/// `blocking_operation_wait`, which runs it on another thread while the
/// `Fiber` waits, so the `Thread`'s other `Fiber`s run meanwhile; what the
/// scheduler raises where it takes the sleep over is answered.
pub(crate) fn without_gvl(
    task: Option<&Task>,
    parker: &dyn ThreadParker,
    offload: bool,
    sleep: impl FnOnce(),
) -> Result<(), MagnusError> {
    let sleeper = Sleeper { task, parker };
    let data = ptr::addr_of!(sleeper).cast_mut().cast::<c_void>();
    let flags = RB_NOGVL_INTR_FAIL | if offload { RB_NOGVL_OFFLOAD_SAFE } else { 0 };
    let mut slept = false;
    let outcome = magnus::rb_sys::protect(|| {
        // SAFETY: `func` and `closure` come from `call_via`, which keeps the
        // closure alive across the call; `sleeper` outlives it on this frame,
        // and Ruby calls `wake_sleeper` with it only while the sleep runs.
        // What Ruby raises lands in this `protect`.
        slept = call_via(sleep, |func, closure| unsafe {
            rb_sys::rb_nogvl(Some(func), closure, Some(wake_sleeper), data, flags)
        })
        .is_ok();
        rb_sys::Qnil as rb_sys::VALUE
    });
    if !slept && let Some(task) = task {
        task.signal();
    }
    outcome.map(drop)
}

/// `rb_nogvl` declines to run its function while Ruby holds anything for the
/// `Thread`, rather than raising.
const RB_NOGVL_INTR_FAIL: std::os::raw::c_int = rb_sys::RB_NOGVL_INTR_FAIL.cast_signed();

/// `rb_nogvl` may hand its function to the `Fiber` scheduler's
/// `blocking_operation_wait`; a Ruby without the hook ignores it. Ruby 3.3's
/// headers do not name the flag, so its value is spelled here.
const RB_NOGVL_OFFLOAD_SAFE: std::os::raw::c_int = 0x4;

/// Make `call` again each time a signal ended its wait, taking what Ruby woke
/// the `Thread` for in between, as Linux restarts a call once the signal that
/// woke it is handled. What Ruby raised into a wait of the call, or raises
/// there, is raised by the entry itself, as the host app's own mask allows,
/// though the call answered as it was raised.
pub(crate) fn restart_call<T>(
    ruby: &Ruby,
    mut call: impl FnMut() -> Result<T, Errno>,
) -> Result<Result<T, Errno>, MagnusError> {
    loop {
        let answer = call();
        let restart = matches!(answer, Err(Errno::Restart));
        if restart {
            sched::exit_to_user_mode_loop();
        }
        if let Some(error) = current::take_pending() {
            return Err(error);
        }
        if !restart {
            return Ok(answer);
        }
        keep_pending_jump(|| ruby.thread_check_ints())?;
    }
}

/// End the sleep, called by Ruby without the GVL as its unblocking
/// function, whenever it wakes the `Thread`: for an exception, a trap, or
/// `Thread#wakeup`, which only the GVL tells apart.
unsafe extern "C" fn wake_sleeper(sleeper: *mut c_void) {
    // SAFETY: `without_gvl` passes its own `Sleeper`, alive for the whole
    // sleep Ruby calls this from.
    let sleeper = unsafe { &*sleeper.cast::<Sleeper<'_>>() };
    if let Some(task) = sleeper.task {
        task.signal();
    }
    sleeper.parker.unpark();
}

/// Ask a host app's policy what `call` hands it, recorded as `reenter_as_span`
/// records a span named `name`. A policy that raises refuses, so the guest's
/// call fails and its script goes on; the span keeps what it raised, and
/// anything but a `StandardError` is left pending for the host.
pub(crate) fn ask_policy(
    name: &'static str,
    entry: &Payload,
    call: impl FnOnce(&Ruby) -> Result<Value, MagnusError>,
) -> bool {
    let ask = || {
        let ruby = Ruby::get().expect("Ruby handle unavailable in a policy");
        call(&ruby)
            .map(|answer| answer.to_bool())
            .map_err(|error| set_pending_raised(&ruby, &error))
    };
    let answer = reenter_as_span(name, entry, ask, |answer| {
        let decision = (
            Key::Borrowed("allowed"),
            TraceValue::Bool(matches!(answer, Ok(true))),
        );
        match answer {
            Err(Some(exception)) => vec![decision, (EXCEPTION, TraceValue::from(exception))],
            _ => vec![decision],
        }
    });
    matches!(answer, Some(Ok(true)))
}

/// What a callback raised, as its span records it, leaving anything but a
/// `StandardError` pending for the host; a throw records nothing.
pub(crate) fn set_pending_raised(ruby: &Ruby, error: &MagnusError) -> Option<Exception> {
    // Set first, as reading its message may be interrupted too.
    let _ = run::set_pending_unless_standard(ruby, error.clone());
    exception_of(ruby, error)
}

/// Run `f` as `reenter` does, recorded as a span named `name` from the call
/// to its answer, as Linux traces a FUSE request from its send to its end:
/// `entry` says what was asked, and `exit` what `f` answered. A call that
/// ends the run closes with what the run holds, as the root records it: its
/// exception, or as forced for what is no exception. A caller gone lets the
/// span go there, so it closes as forced where the call was given up.
pub(crate) fn reenter_as_span<R>(
    name: &'static str,
    entry: &Payload,
    f: impl FnOnce() -> R,
    exit: impl FnOnce(&R) -> Vec<(Key, TraceValue)>,
) -> Option<R> {
    let span = Span::enter(name, entry);
    let outcome = reenter(|| {
        let held_before = run::pending();
        let answer = f();
        let exception = (!held_before)
            .then(|| {
                let ruby = Ruby::get().expect("Ruby handle unavailable in a callback");
                run::held_error().map(|error| exception_of(&ruby, &error))
            })
            .flatten();
        (answer, exception)
    });
    if let (Some(span), Some((answer, exception))) = (span, &outcome) {
        match exception {
            None => span.exit(&exit(answer)),
            Some(Some(exception)) => {
                span.record(&exit(answer));
                span.exit(&[(EXCEPTION, TraceValue::from(exception))]);
            }
            Some(None) => drop(span),
        }
    }
    outcome.map(|(answer, _)| answer)
}

/// Run `f`, which calls Ruby, holding the GVL: on the run's caller when a
/// guest's thread asks, inline when the GVL is already held. `None` when the
/// run's caller is gone, as a Fiber left suspended in a callback and collected
/// is, so nothing of Ruby is reached.
pub(crate) fn reenter<F, R>(f: F) -> Option<R>
where
    F: FnOnce() -> R,
{
    // The callback is the host app's code, so the run pauses while its
    // caller answers it.
    if handoff::is_on_guest() {
        return sched::pause(|| handoff::run_on_caller(|| reenter(f))).flatten();
    }
    if !run::pending() {
        return Some(f());
    }
    let before = run::errors_left();
    Some(keep_jump_unless(f, |_| run::error_left_since(before)))
}

/// Run `f`, which calls Ruby, so the run's pending `throw` keeps its target
/// unless `f` ends in an error, as `keep_jump` has it.
pub(super) fn keep_pending_jump<F, T>(f: F) -> Result<T, MagnusError>
where
    F: FnOnce() -> Result<T, MagnusError>,
{
    if !run::pending() {
        return f();
    }
    keep_jump(f)
}

/// Run `f`, which calls Ruby, so a `throw` under way keeps its target, unless
/// `f` ends in an error of its own, which takes its place as one leaving a
/// Ruby `ensure` does.
pub(crate) fn keep_jump<F, T>(f: F) -> Result<T, MagnusError>
where
    F: FnOnce() -> Result<T, MagnusError>,
{
    keep_jump_unless(f, |outcome| outcome.as_ref().err().cloned())
}

/// Run `f`, which calls Ruby, so a jump under way, a `throw` or a `Thread`'s
/// end, keeps its target, unless `left_by` answers the later error `f` ended
/// in, which takes the jump's place.
///
/// CRuby keeps the target on the Fiber rather than in the jump, and a `catch`
/// completing inside `f` clears it. `rb_ensure` puts it back after running its
/// ensure function, which is `f`, and leaves the later jump's where that
/// function jumps away itself. A later exception has no target, and the
/// first jump's left standing would be taken for the exception Ruby is
/// handling, so it is cleared.
pub(super) fn keep_jump_unless<F, R, L>(f: F, left_by: L) -> R
where
    F: FnOnce() -> R,
    L: FnOnce(&R) -> Option<MagnusError>,
{
    struct JumpCtx<F, R, L> {
        gvl: GvlCtx<F, R>,
        left_by: Option<L>,
        /// Whether an exception took the jump's place.
        replaced: bool,
    }

    /// The body `rb_ensure` runs before `f`, which does nothing.
    unsafe extern "C" fn do_nothing(_: rb_sys::VALUE) -> rb_sys::VALUE {
        rb_sys::Qnil as rb_sys::VALUE
    }

    /// Runs `f`, then goes on in the jump it ended in. No local here needs
    /// dropping as that jump leaves the frame.
    unsafe extern "C" fn ensure<F, R, L>(data: rb_sys::VALUE) -> rb_sys::VALUE
    where
        F: FnOnce() -> R,
        L: FnOnce(&R) -> Option<MagnusError>,
    {
        // SAFETY: `data` is the `JumpCtx<F, R, L>` below, borrowed by nothing
        // else for the length of the call.
        let ctx = unsafe { &mut *(data as *mut JumpCtx<F, R, L>) };
        // SAFETY: the `GvlCtx` is `trampoline`'s own kind, and is run once.
        unsafe { trampoline::<F, R>(ptr::addr_of_mut!(ctx.gvl).cast::<c_void>()) };
        if let (Some(Ok(outcome)), Some(left_by)) = (&ctx.gvl.result, ctx.left_by.take())
            && let Some(error) = left_by(outcome)
        {
            if matches!(error.error_type(), ErrorType::Jump(_)) {
                // SAFETY: only `rb_ensure` and the `protect` around it stand
                // between this frame and where the jump is caught.
                unsafe { magnus::rb_sys::resume_error(error) };
            }
            ctx.replaced = true;
        }
        rb_sys::Qnil as rb_sys::VALUE
    }

    let mut ctx = JumpCtx::<F, R, L> {
        gvl: GvlCtx {
            f: Some(f),
            result: None,
        },
        left_by: Some(left_by),
        replaced: false,
    };
    let data = ptr::addr_of_mut!(ctx);
    // What is caught is the jump `f` ended in, which its result already tells.
    let _ = magnus::rb_sys::protect(|| {
        // SAFETY: `ctx` outlives the call on this frame; `ensure` runs the
        // closure once, under `catch_unwind`, and what it jumps out by lands
        // in this `protect`.
        unsafe {
            rb_sys::rb_ensure(
                Some(do_nothing),
                rb_sys::Qnil as rb_sys::VALUE,
                Some(ensure::<F, R, L>),
                data as rb_sys::VALUE,
            )
        }
    });
    if ctx.replaced {
        // SAFETY: the caller holds the GVL, and `nil` is what Ruby keeps while
        // it handles no exception.
        unsafe { rb_sys::rb_set_errinfo(rb_sys::Qnil as rb_sys::VALUE) };
    }
    match ctx.gvl.result.take() {
        Some(Ok(value)) => value,
        Some(Err(panic)) => resume_unwind(panic),
        None => unreachable!("rb_ensure always runs its ensure function"),
    }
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

    /// Whether the calling `Thread`, outside any run, has a fatal signal pending.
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

    /// How many times a wait on time alone, ending `after` it is made, is
    /// made before it answers, and what it answers, each made through
    /// `restart_call`.
    fn waits_made(
        ruby: &Ruby,
        after: Duration,
    ) -> (usize, Result<Result<Option<()>, Errno>, MagnusError>) {
        let mut waits = 0;
        let answer = restart_call(ruby, || {
            waits += 1;
            let ends = Instant::now() + after;
            do_poll(|| Some(ends), |_| None::<()>)
        });
        (waits, answer)
    }

    /// Leave an interrupt pending on this `Thread` that raises nothing, as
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
        let start = Instant::now();
        let (_, answer) = waits_made(&ruby, Duration::from_millis(10));
        assert_eq!(
            (answer.ok(), start.elapsed() >= Duration::from_millis(10)),
            (Some(Ok(None)), true),
            "a wait begun while Ruby holds only what raises nothing for the Thread must go on \
             until its own end, and answer as a wait nothing woke"
        );
    }

    #[ruby_test]
    fn a_sleep_ruby_declines_to_give_the_gvl_up_for_is_a_signal_on_its_task() {
        let ruby = Ruby::get().unwrap();
        testing::kobako(&ruby);
        let (slept, result) = sched::run_syscall(|| {
            what_raises_nothing_is_pending();
            let task = Task::current();
            let parker = sched::own_parker();
            let mut slept = false;
            let _ = without_gvl(Some(&task), parker.as_ref(), false, || slept = true);
            let ends = Instant::now() + Duration::from_millis(10);
            (slept, do_poll(|| Some(ends), |_| None::<()>))
        });
        let _ = ruby.thread_check_ints();
        assert_eq!(
            (slept, result),
            (false, Err(Errno::Restart)),
            "a sleep begun while Ruby holds something for the Thread must not begin, so the \
             wait it belongs to ends for its entry to ask Ruby"
        );
    }

    /// Whether Ruby holds an interrupt or a signal for this `Thread`.
    fn interrupt_pending() -> bool {
        // SAFETY: `rb_thread_interrupted` only reads the current `Thread`'s flags.
        unsafe { rb_sys::rb_thread_interrupted(rb_sys::rb_thread_current()) != 0 }
    }

    /// Send this process the signal its trap raises for, and stand until Ruby
    /// holds it for the `Thread`, so the handler runs as the `Thread` next asks
    /// Ruby what woke it.
    fn a_trap_that_raises_arrives() {
        unsafe extern "C" {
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
        // A wait of a Thread outside any run has no end of its own; one past
        // any slowdown stands for that, so the wait reaches its sleep, where
        // Ruby is asked what it holds.
        let (waits, answer) = waits_made(&ruby, testing::MAX_WAIT);
        let _: Result<Value, _> = ruby.eval(r#"Signal.trap("USR1", "DEFAULT")"#);
        let result = answer.map_err(|error| error.to_string());
        assert_eq!(
            (
                waits,
                result
                    .as_ref()
                    .err()
                    .map(|message| message.contains("late"))
            ),
            (1, Some(true)),
            "a wait outside any run, begun as a trap whose handler raises is pending, must \
             end at once, and the call must raise what the handler raised; it answered \
             {result:?}"
        );
    }
}
