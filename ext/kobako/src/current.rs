//! Which task a Ruby Thread carries out, for the runtime's `current`.
//!
//! Ruby schedules its Threads over native threads and may go on with one on
//! another native thread each time it wakes, so nothing here is kept by native
//! thread. A Fiber inside a run carries out that run's task. A Thread outside
//! any run is a task of its own, kept on the Thread itself and collected with
//! it, beside what Ruby raised into a wait of that Thread for the entry that
//! made the call to raise.

use std::sync::{Mutex, PoisonError};

use kobako_runtime::sched::Task;
use magnus::rb_sys::FromRawValue;
use magnus::{prelude::*, Error as MagnusError, RModule, Ruby, Thread, Value};

use super::handoff;
use super::run;

/// The name a Thread keeps its own task under, hidden from Ruby as it is no
/// instance variable's name.
const TASK_IVAR: &str = "kobako_task";

/// The task a Ruby Thread outside any run carries out, and what Ruby raised
/// into a wait of the Thread's.
#[magnus::wrap(class = "Kobako::ThreadTask", free_immediately, size)]
struct ThreadTask {
    task: Task,
    raised: Mutex<Option<run::Escape>>,
}

/// Defines `Kobako::ThreadTask`.
pub(crate) fn register(ruby: &Ruby, kobako: RModule) -> Result<(), MagnusError> {
    crate::define_wrapped::<ThreadTask>(ruby, kobako, "ThreadTask").map(drop)
}

/// Whether the calling thread is a Thread of Ruby's that is no guest's.
pub(crate) fn is_on_ruby_thread() -> bool {
    // SAFETY: `ruby_native_thread_p` asks only whether the calling thread is
    // Ruby's, on any thread.
    !handoff::on_guest() && unsafe { rb_sys::ruby_native_thread_p() } != 0
}

/// The calling Ruby Thread, which holds the GVL wherever this extension runs
/// on it.
fn thread() -> Option<Thread> {
    // SAFETY: `rb_thread_current` reads the calling Thread's own execution
    // context, and its answer is a Thread.
    is_on_ruby_thread()
        .then(|| Thread::from_value(unsafe { Value::from_raw(rb_sys::rb_thread_current()) }))
        .flatten()
}

/// The task the calling Ruby Thread carries out, or `None` on a thread that
/// is not Ruby's or is a guest's, which carries its own.
pub(crate) fn task() -> Option<Task> {
    let thread = thread()?;
    run::current_run()
        .map(|run| run.task().clone())
        .or_else(|| with_own(thread, |own| own.task.clone()))
}

/// Keep what Ruby raised into a wait of the calling Thread, for the entry
/// that made the call to raise; the first one kept wins. Ruby raises into a
/// wait of its own alone, which Windows has none of.
#[cfg(unix)]
pub(crate) fn raise_later(raised: MagnusError) {
    let Some(thread) = thread() else {
        return;
    };
    with_own(thread, |own| {
        lock(&own.raised).get_or_insert_with(|| run::Escape::new(raised));
    });
}

/// What Ruby raised into a wait of the calling Thread, taken to raise.
pub(crate) fn take_raised() -> Option<MagnusError> {
    with_own(thread()?, |own| lock(&own.raised).take())
        .flatten()
        .map(run::Escape::into_error)
}

/// Run `f` on what `thread` keeps outside any run, made the first time it is
/// asked for, on that Thread. None is made while Ruby collects, where nothing
/// may be allocated.
fn with_own<R>(thread: Thread, f: impl FnOnce(&ThreadTask) -> R) -> Option<R> {
    if let Ok(Some(own)) = thread.ivar_get::<_, Option<&ThreadTask>>(TASK_IVAR) {
        return Some(f(own));
    }
    // SAFETY: `rb_during_gc` only reads whether a collection is under way.
    if unsafe { rb_sys::rb_during_gc() } != 0 {
        return None;
    }
    let own = ThreadTask {
        task: Task::default(),
        raised: Mutex::new(None),
    };
    let answer = f(&own);
    thread.ivar_set(TASK_IVAR, own).ok()?;
    Some(answer)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
