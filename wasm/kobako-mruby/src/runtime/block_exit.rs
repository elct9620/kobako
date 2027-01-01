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
//! held exit in place, and one exiting again replaces it, as in Ruby. A Call
//! that block makes holds exits of its own, so one leaving a block there ends
//! at that Call.
//!
//! The mruby frame an exit left has already unwound by the time the host
//! answers, so nothing else keeps it alive and each slot roots its own. One
//! taken loses that root, and the caller either re-raises it, which roots it
//! again through mruby's own exception slot, or drops it.

use std::collections::VecDeque;

use beni::value::BoxValue;
use beni::{Mrb, Value};

use kobako_core::instance_cell::InstanceCell;

/// An exit rooted on the instance's one VM.
type RootedExit = BoxValue<'static, Value>;

/// The slot for the `break` or `return` a guest block left with. Each method
/// holds its borrow only for its own body, so none outlives a write.
pub(crate) struct HeldExit(InstanceCell<Option<RootedExit>>);

impl HeldExit {
    /// Hold `exit` in place of whatever was held.
    pub(crate) fn set(&self, mrb: &'static Mrb, exit: Value) {
        // SAFETY: see type doc.
        unsafe { *self.0.get() = Some(BoxValue::new(mrb, exit)) };
    }

    /// Run `call`, one Call out to a Service, with no exit held at its start,
    /// and answer what a block left with during it. The exit held before is
    /// held again after, rooted meanwhile.
    pub(crate) fn scope<R>(&self, call: impl FnOnce() -> R) -> (R, Option<Value>) {
        // SAFETY: see type doc.
        let outer = unsafe { (*self.0.get()).take() };
        let answer = call();
        // SAFETY: see type doc.
        let left = unsafe { std::mem::replace(&mut *self.0.get(), outer) };
        (answer, left.map(|exit| *exit))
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
    exceptions: VecDeque<(u32, RootedExit)>,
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
    pub(crate) fn hold(&self, mrb: &'static Mrb, seq: u32, exception: Value) {
        // SAFETY: see type doc.
        let raises = unsafe { &mut *self.0.get() };
        if raises.exceptions.len() == HELD_RAISES {
            raises.exceptions.pop_front();
        }
        raises
            .exceptions
            .push_back((seq, BoxValue::new(mrb, exception)));
    }

    /// Take what the block of the yield `seq` raised. A host that names no
    /// yield means the newest one it sent.
    pub(crate) fn take(&self, seq: Option<u32>) -> Option<Value> {
        // SAFETY: see type doc.
        let raises = unsafe { &mut *self.0.get() };
        let seq = seq.unwrap_or(raises.yields.wrapping_sub(1));
        let at = raises
            .exceptions
            .iter()
            .position(|(number, _)| *number == seq)?;
        let (_, exception) = raises.exceptions.remove(at)?;
        Some(*exception)
    }
}

/// What guest blocks raised, waiting for a Service to let one go.
pub(crate) static BLOCK_RAISES: HeldRaises = HeldRaises(InstanceCell::new(Raises {
    yields: 0,
    exceptions: VecDeque::new(),
}));

/// The `break` or `return` the most recent guest block of the innermost Call
/// left with, waiting for the Service it unwinds to answer.
pub(crate) static BLOCK_EXIT: HeldExit = HeldExit(InstanceCell::new(None));
