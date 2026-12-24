//! How a guest block left, held across the host round-trip.
//!
//! A block that raises or breaks does not end the invocation where it
//! stops: the host unwinds or re-raises at the Service's `yield` site, and
//! only then does the answer come back. When it does, the caller continues
//! the exit the block took rather than a reconstruction of it, which is
//! what the same frames would do with no Sandbox between them.
//!
//! A Service may let a raise go long after it rescued it, having yielded
//! again since, so a raise waits under the number of its yield and only an
//! answer naming that number takes it. A failure with no exception of its
//! own, such as a refused block value, finds nothing under its number and
//! so is never answered with another's.
//!
//! A `break` or `return` cannot be rescued, only unwound through, so it
//! waits for the break answer alone. A Service unwinding through its
//! `ensure` may yield again; that block running to its end leaves the
//! held exit in place, and one exiting again replaces it, as in Ruby.

use std::collections::VecDeque;

use beni::Value;
use beni::sys::AsRawValue;

use kobako_core::instance_cell::InstanceCell;

/// Root `exit` against GC: the mruby frame it left has already unwound by
/// the time the host answers, so nothing else keeps it alive.
fn root(mrb: &beni::Mrb, exit: Value) {
    // SAFETY: `exit` is live on this VM, and `unroot` pairs with this as it
    // leaves its slot.
    unsafe { beni::sys::mrb_gc_register(mrb.as_ptr(), exit.as_raw()) };
}

/// Release the root of an `exit` leaving its slot. The caller either
/// re-raises it, which roots it again through mruby's own exception slot,
/// or drops it.
fn unroot(mrb: &beni::Mrb, exit: Value) -> Value {
    // SAFETY: paired with the register in `root`.
    unsafe { beni::sys::mrb_gc_unregister(mrb.as_ptr(), exit.as_raw()) };
    exit
}

/// The slot for the `break` or `return` a guest block left with. Each method
/// holds its borrow only for its own body, so none outlives a write.
pub(crate) struct HeldExit(InstanceCell<Option<Value>>);

impl HeldExit {
    /// Hold `exit` in place of whatever was held.
    pub(crate) fn set(&self, mrb: &beni::Mrb, exit: Value) {
        let _ = self.take(mrb);
        root(mrb, exit);
        // SAFETY: see type doc.
        unsafe { *self.0.get() = Some(exit) };
    }

    /// Take the held exit.
    pub(crate) fn take(&self, mrb: &beni::Mrb) -> Option<Value> {
        // SAFETY: see type doc.
        let exit = unsafe { (*self.0.get()).take() }?;
        Some(unroot(mrb, exit))
    }
}

/// How many raises wait at once, as many as JNI promises a native method
/// local references. One past it lets the oldest go, so a Service yielding
/// without end cannot fill the guest's memory with what it rescued.
const HELD_RAISES: usize = 16;

/// The exceptions guest blocks raised, each under its yield's number, oldest
/// first. Each method holds its borrow only for its own body, so none
/// outlives a write.
pub(crate) struct HeldRaises(InstanceCell<Raises>);

struct Raises {
    /// How many yields the host sent, which numbers the next one.
    yields: u32,
    held: VecDeque<(u32, Value)>,
}

impl HeldRaises {
    /// The number of the yield the host just sent, counted from `0` as the
    /// host counts it. Every yield is counted, whether its block runs or not.
    pub(crate) fn count_yield(&self) -> u32 {
        // SAFETY: see type doc.
        let raises = unsafe { &mut *self.0.get() };
        let seq = raises.yields;
        raises.yields = seq.wrapping_add(1);
        seq
    }

    /// Hold what the block of the yield `seq` raised.
    pub(crate) fn hold(&self, mrb: &beni::Mrb, seq: u32, exception: Value) {
        root(mrb, exception);
        // SAFETY: see type doc.
        let raises = unsafe { &mut *self.0.get() };
        let oldest = (raises.held.len() == HELD_RAISES)
            .then(|| raises.held.pop_front())
            .flatten();
        raises.held.push_back((seq, exception));
        if let Some((_, spent)) = oldest {
            unroot(mrb, spent);
        }
    }

    /// Take what the block of the yield `seq` raised. A host that names no
    /// yield means the newest one it sent.
    pub(crate) fn take(&self, mrb: &beni::Mrb, seq: Option<u32>) -> Option<Value> {
        // SAFETY: see type doc.
        let raises = unsafe { &mut *self.0.get() };
        let seq = seq.unwrap_or(raises.yields.wrapping_sub(1));
        let at = raises.held.iter().position(|(held, _)| *held == seq)?;
        let (_, exception) = raises.held.remove(at)?;
        Some(unroot(mrb, exception))
    }
}

/// What guest blocks raised, waiting for a Service to let one go.
pub(crate) static BLOCK_RAISES: HeldRaises = HeldRaises(InstanceCell::new(Raises {
    yields: 0,
    held: VecDeque::new(),
}));

/// The `break` or `return` the most recent guest block left with, waiting
/// for the Service it unwinds to answer.
pub(crate) static BLOCK_EXIT: HeldExit = HeldExit(InstanceCell::new(None));
