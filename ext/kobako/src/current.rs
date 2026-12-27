//! Which task a Ruby `Thread` carries out, for the runtime's `current`.
//!
//! Ruby schedules its `Thread`s over native threads and may go on with one on
//! another native thread each time it wakes, so nothing here is kept by native
//! thread. A `Fiber` inside a run carries out that run's task. A `Thread` outside
//! any run is a task of its own, kept on the `Thread` itself and collected with
//! it, beside what Ruby raised into a wait of that `Thread` for the entry that
//! made the call to raise.

use kobako_runtime::sched::Task;
use magnus::rb_sys::FromRawValue;
use magnus::{Error as MagnusError, RModule, Ruby, Thread, Value, prelude::*};

use super::handoff;
use super::run;

/// The name a `Thread` keeps its own task under, hidden from Ruby as it is no
/// instance variable's name.
const TASK_IVAR: &str = "kobako_task";

/// The task a Ruby `Thread` outside any run carries out, and what Ruby raised
/// into a wait of the `Thread`'s.
#[magnus::wrap(class = "Kobako::ThreadTask", free_immediately, size)]
struct ThreadTask {
    task: Task,
    pending_error: run::PendingErrorSlot,
}

/// Defines `Kobako::ThreadTask`.
pub(crate) fn register(ruby: &Ruby, kobako: RModule) -> Result<(), MagnusError> {
    crate::define_wrapped::<ThreadTask>(ruby, kobako, "ThreadTask").map(drop)
}

/// Whether the calling thread is a `Thread` of Ruby's that is no guest's.
pub(crate) fn is_on_ruby_thread() -> bool {
    // SAFETY: `ruby_native_thread_p` asks only whether the calling thread is
    // Ruby's, on any thread.
    !handoff::is_on_guest() && unsafe { rb_sys::ruby_native_thread_p() } != 0
}

/// The calling Ruby `Thread`, which holds the GVL wherever this extension runs
/// on it.
fn thread() -> Option<Thread> {
    // SAFETY: `rb_thread_current` reads the calling `Thread`'s own execution
    // context, and its answer is a `Thread`.
    is_on_ruby_thread()
        .then(|| Thread::from_value(unsafe { Value::from_raw(rb_sys::rb_thread_current()) }))
        .flatten()
}

/// The task the calling Ruby `Thread` carries out, or `None` on a thread that
/// is not Ruby's or is a guest's, which carries its own.
pub(crate) fn task() -> Option<Task> {
    let thread = thread()?;
    run::current_run()
        .map(|run| run.task())
        .or_else(|| with_thread_task(thread, |thread_task| thread_task.task.clone()))
}

/// Leave what Ruby raised into a wait of the calling `Thread` pending, for the
/// entry that made the call to raise; the first one set wins. Ruby raises into
/// a wait of its own alone, which Windows has none of.
#[cfg(unix)]
pub(crate) fn set_pending(error: MagnusError) {
    let Some(thread) = thread() else {
        return;
    };
    with_thread_task(thread, |thread_task| {
        thread_task.pending_error.keep_first(error)
    });
}

/// What Ruby raised into a wait of the calling `Thread`, taken to raise.
pub(crate) fn take_pending() -> Option<MagnusError> {
    with_thread_task(thread()?, |thread_task| thread_task.pending_error.take())
        .flatten()
        .map(run::PendingError::into_error)
}

/// Run `f` on what `thread` keeps outside any run, made the first time it is
/// asked for, on that `Thread`. None is made while Ruby collects, where nothing
/// may be allocated.
fn with_thread_task<R>(thread: Thread, f: impl FnOnce(&ThreadTask) -> R) -> Option<R> {
    if let Ok(Some(thread_task)) = thread.ivar_get::<_, Option<&ThreadTask>>(TASK_IVAR) {
        return Some(f(thread_task));
    }
    // SAFETY: `rb_during_gc` only reads whether a collection is under way.
    if unsafe { rb_sys::rb_during_gc() } != 0 {
        return None;
    }
    let thread_task = ThreadTask {
        task: Task::default(),
        pending_error: run::PendingErrorSlot::default(),
    };
    let answer = f(&thread_task);
    thread.ivar_set(TASK_IVAR, thread_task).ok()?;
    Some(answer)
}
