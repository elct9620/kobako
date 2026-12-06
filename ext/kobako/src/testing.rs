//! What the ext's own tests share: the Ruby constants a run needs, a pause
//! that holds a Thread where a test wants it, and a Thread interrupted there.

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;
use std::time::{Duration, Instant};

use magnus::{value::ReprValue, Error, RModule, Ruby, Value};

/// Far past any slowdown, so reaching it means the other side jammed.
pub(crate) const MAX_WAIT: Duration = Duration::from_secs(10);

/// `Kobako`, with what a run needs registered once for the test binary's
/// one Ruby VM.
pub(crate) fn kobako(ruby: &Ruby) -> RModule {
    static REGISTERED: Once = Once::new();
    let kobako = ruby.define_module("Kobako").expect("Kobako is defined");
    REGISTERED.call_once(|| {
        let _ = kobako_runtime::sched::register_parker(Box::new(crate::park::RubyThreads));
        crate::caller::register(kobako).expect("the run's classes are defined");
    });
    kobako
}

/// A point a Thread stops at once a test armed it, until the test lets it
/// go, so what must land while the Thread is there lands there.
pub(crate) struct Pause {
    armed: AtomicBool,
    reached: AtomicBool,
    released: AtomicBool,
}

impl Pause {
    pub(crate) const fn new() -> Self {
        Self {
            armed: AtomicBool::new(false),
            reached: AtomicBool::new(false),
            released: AtomicBool::new(false),
        }
    }

    /// Stop the next Thread that reaches the point.
    fn arm(&self) {
        self.reached.store(false, Ordering::SeqCst);
        self.released.store(false, Ordering::SeqCst);
        self.armed.store(true, Ordering::SeqCst);
    }

    /// The point itself: where armed, wait to be let go.
    pub(crate) fn reach(&self) {
        if !self.armed.swap(false, Ordering::SeqCst) {
            return;
        }
        self.reached.store(true, Ordering::SeqCst);
        let ends = Instant::now() + MAX_WAIT;
        while !self.released.load(Ordering::SeqCst) {
            assert!(Instant::now() < ends, "a paused Thread was never let go");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// What a Thread running `body` answers when a `RuntimeError` is raised into
/// it while it stands at `pause`, or what it raised.
pub(crate) fn interrupted_at<R>(
    ruby: &Ruby,
    pause: &'static Pause,
    body: fn(&Ruby) -> R,
) -> Result<Value, Error>
where
    R: magnus::method::BlockReturn + 'static,
{
    pause.arm();
    let thread = ruby.thread_create_from_fn(body);
    let ends = Instant::now() + MAX_WAIT;
    while !pause.reached.load(Ordering::SeqCst) {
        assert!(Instant::now() < ends, "the Thread never reached the pause");
        let _: Value = ruby.eval("sleep 0.001")?;
    }
    let _: Value = thread.funcall("raise", (ruby.exception_runtime_error(), "late"))?;
    pause.released.store(true, Ordering::SeqCst);
    thread.funcall("value", ())
}

/// Outside the GVL, for a Thread that must come back to Ruby with an
/// interrupt pending.
pub(crate) static OUTSIDE_THE_GVL: Pause = Pause::new();

/// Give the GVL up and take it back with no interrupt check, as a run's
/// caller does, standing at `OUTSIDE_THE_GVL` meanwhile.
pub(crate) fn leave_the_gvl() {
    unsafe extern "C" fn stand(_: *mut c_void) -> *mut c_void {
        OUTSIDE_THE_GVL.reach();
        ptr::null_mut()
    }

    // SAFETY: `stand` touches nothing of Ruby and needs no argument.
    unsafe {
        rb_sys::rb_thread_call_without_gvl2(Some(stand), ptr::null_mut(), None, ptr::null_mut());
    }
}
