//! Which task a Ruby Thread carries out, for the runtime's `current`.
//!
//! Ruby schedules its Threads over native threads and may go on with one on
//! another native thread each time it takes the GVL back, so nothing here is
//! kept by native thread. A Fiber inside a run carries out that run's task. A
//! Thread outside any run is a task of its own, kept on the Thread itself and
//! collected with it. A Thread that gave the GVL up cannot ask Ruby for
//! either, so the stretch without the GVL names its task as it starts, in
//! storage CRuby keeps for each Thread and answers from without the GVL.

use std::ffi::c_void;
use std::ptr;
use std::sync::OnceLock;

use kobako_runtime::sched::Current;
use magnus::rb_sys::FromRawValue;
use magnus::{prelude::*, Error as MagnusError, RModule, Ruby, Thread, Value};

use super::escape;
use super::handoff;

/// Where CRuby keeps, for each Thread, the stretch without the GVL it is in.
static RELEASED: OnceLock<rb_sys::rb_internal_thread_specific_key_t> = OnceLock::new();

/// The name a Thread keeps its own task under, hidden from Ruby as it is no
/// instance variable's name.
const OWN: &str = "kobako_task";

/// The task a Ruby Thread outside any run carries out.
#[magnus::wrap(class = "Kobako::ThreadTask", free_immediately, size)]
struct ThreadTask(Current);

/// One stretch a Thread spends without the GVL, standing on that Thread's
/// stack, which goes with the Thread wherever Ruby goes on with it.
struct Released<'a> {
    task: &'a Current,
}

/// Defines `Kobako::ThreadTask` and takes the storage a stretch without the
/// GVL is kept in.
pub(crate) fn register(ruby: &Ruby, kobako: RModule) -> Result<(), MagnusError> {
    crate::define_wrapped::<ThreadTask>(ruby, kobako, "ThreadTask")?;
    // SAFETY: the caller holds the GVL, which creating a key needs, as it
    // raises once CRuby has none left.
    let key = magnus::rb_sys::protect(|| unsafe {
        rb_sys::rb_internal_thread_specific_key_create() as rb_sys::VALUE
    })?;
    RELEASED.get_or_init(|| key as rb_sys::rb_internal_thread_specific_key_t);
    Ok(())
}

/// The calling Ruby Thread, on a thread of Ruby's that is no guest's.
fn thread() -> Option<rb_sys::VALUE> {
    // SAFETY: `ruby_native_thread_p` asks only whether the calling thread is
    // Ruby's, and `rb_thread_current` reads that thread's own execution
    // context, which Ruby allows without the GVL.
    let ruby_thread = !handoff::on_guest() && unsafe { rb_sys::ruby_native_thread_p() } != 0;
    ruby_thread.then(|| unsafe { rb_sys::rb_thread_current() })
}

/// The stretch without the GVL `thread` is in.
fn released(thread: rb_sys::VALUE) -> *mut c_void {
    match RELEASED.get() {
        // SAFETY: `thread` is a live Thread and `key` one CRuby created; the
        // call is thread safe and needs no GVL.
        Some(&key) => unsafe { rb_sys::rb_internal_thread_specific_get(thread, key) },
        None => ptr::null_mut(),
    }
}

/// Keeps what a Thread's storage held, put back on drop on that same Thread,
/// whatever native thread it is on by then.
struct Stretch {
    thread: rb_sys::VALUE,
    before: *mut c_void,
}

impl Stretch {
    fn enter(thread: rb_sys::VALUE, stretch: *mut c_void) -> Self {
        let before = released(thread);
        set(thread, stretch);
        Self { thread, before }
    }
}

impl Drop for Stretch {
    fn drop(&mut self) {
        set(self.thread, self.before);
    }
}

fn set(thread: rb_sys::VALUE, stretch: *mut c_void) {
    if let Some(&key) = RELEASED.get() {
        // SAFETY: as `released`; the Thread reads what it stores only while
        // the stretch it points at still stands on its stack.
        unsafe { rb_sys::rb_internal_thread_specific_set(thread, key, stretch) };
    }
}

/// Run `f` as a stretch the calling Thread spends without the GVL, carrying
/// out `task`. A thread that is not Ruby's just runs it.
pub(crate) fn releasing<R>(task: &Current, f: impl FnOnce() -> R) -> R {
    let Some(thread) = thread() else {
        return f();
    };
    let stretch = Released { task };
    let _entered = Stretch::enter(thread, ptr::addr_of!(stretch).cast_mut().cast());
    f()
}

/// Run `f`, which takes the GVL back for as long as it runs, inside a stretch
/// without it.
pub(crate) fn retaking<R>(f: impl FnOnce() -> R) -> R {
    let Some(thread) = thread() else {
        return f();
    };
    let _entered = Stretch::enter(thread, ptr::null_mut());
    f()
}

/// Whether the calling Thread is inside a stretch without the GVL.
pub(crate) fn is_released() -> bool {
    thread().is_some_and(|thread| !released(thread).is_null())
}

/// The task the calling Ruby Thread carries out, or `None` on a thread that
/// is not Ruby's or is a guest's, which carries its own.
pub(crate) fn task() -> Option<Current> {
    let thread = thread()?;
    let stretch = released(thread).cast::<Released<'_>>();
    // SAFETY: a stretch stays on the Thread's stack until it takes itself out
    // of the storage, and only that Thread reads it.
    if let Some(stretch) = unsafe { stretch.as_ref() } {
        return Some(stretch.task.clone());
    }
    escape::current_run()
        .map(|run| run.task().clone())
        .or_else(|| own(thread))
}

/// The task `thread` carries out outside any run, made the first time it is
/// asked for. A Thread is asked while it holds the GVL; none is made while
/// Ruby collects, where nothing may be allocated.
fn own(thread: rb_sys::VALUE) -> Option<Current> {
    // SAFETY: `thread` is the calling Thread, which holds the GVL here.
    let thread = Thread::from_value(unsafe { Value::from_raw(thread) })?;
    if let Ok(Some(own)) = thread.ivar_get::<_, Option<&ThreadTask>>(OWN) {
        return Some(own.0.clone());
    }
    // SAFETY: `rb_during_gc` only reads whether a collection is under way.
    if unsafe { rb_sys::rb_during_gc() } != 0 {
        return None;
    }
    let task = Current::default();
    thread.ivar_set(OWN, ThreadTask(task.clone())).ok()?;
    Some(task)
}
