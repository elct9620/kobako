//! Reaching the host from a method this guest defines.
//!
//! The tier below routes a Call without knowing mruby, so it takes the
//! wire's `block_given` bit and nothing else. A block is an mruby value,
//! and the host's yield re-enters through a separate export while this
//! dispatch frame is still parked on the wasm stack — so something has to
//! hold it there. Both halves live here, in one call, because they are one
//! fact: a caller that passed the bit without parking the block would have
//! the host yield into nothing, and one that parked it without the bit
//! would have a block silently ignored.
//!
//! The payload is bytes this crate never reads. A gem writes it into the
//! Call's message before calling and decodes the answer after, which is
//! also what keeps every raise it might do outside the parked block's
//! lifetime.

use beni::{Proc, Value};
use kobako_core::proxy;

pub use kobako_core::{DispatchError, ReplyValue};
pub use kobako_transport::envelope::{CallMessage, Target};

use crate::reply_room;
use crate::runtime::block_exit::BLOCK_EXIT;
use crate::runtime::block_stack::BlockFrame;

/// Round one Call through the host and hand back the body its Reply
/// tagged, with `block` reachable by the host's yields for as long as the
/// call is out.
///
/// `block` is the block an mruby method received, `None` when the caller
/// passed none — which parks nothing and tells the host there is nothing to
/// yield to.
///
/// A refusal arrives typed on the envelope rather than as payload bytes,
/// so a gem reads the host's reason for saying no without owning a
/// representation for it.
///
/// An exit `block` took by `break` or `return` ends with this call, so one
/// from here is never taken for the exit of a call this one runs inside.
pub fn dispatch(message: CallMessage, block: Option<Proc>) -> Result<ReplyValue, DispatchError> {
    let (answer, _exit) = dispatch_with_exit(message, block);
    answer
}

/// `dispatch` beside the exit `block` took, for the caller to continue where
/// the answer is a break.
pub(crate) fn dispatch_with_exit(
    message: CallMessage,
    block: Option<Proc>,
) -> (Result<ReplyValue, DispatchError>, Option<Value>) {
    BLOCK_EXIT.scope(|| {
        reply_room::reserve();
        let frame = BlockFrame::park(block);
        let answer = proxy::dispatch(message, frame.block_given());
        drop(frame);
        answer
    })
}
