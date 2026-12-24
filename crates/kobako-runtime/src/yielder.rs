//! Engine-neutral block-yield re-entry contract, free of `magnus` and of
//! any wasmtime type.
//!
//! During a guest→host dispatch, a Service method may yield to a guest
//! block. The host drives that re-entry through a `Yielder`: it ships the
//! yield-arguments payload into the in-flight guest and returns the
//! decoded Yield Reply. What backs the re-entry — a wasmtime `Caller`, some
//! other engine handle — is the implementer's concern; the dispatch
//! contract sees only this trait.

use kobako_transport::envelope::{DowncallMessage, YieldReply};

use crate::endpoint::checked_payload_len;
use crate::error::Trap;

/// The failure a frontend raises for a yield the guest binary answers
/// `Unsupported`, worded by the host, which knows the operation it asked for.
pub const UNSUPPORTED_YIELD_MESSAGE: &str =
    "the Sandbox runtime does not support yielding to a block";

/// Refuse a yield whose arguments put `request` past the message cap, naming
/// why the block cannot receive them. A frontend asks before it yields, since
/// the service made the arguments and the block has not run: the failure is
/// the service's, where a `Trap` is the exchange's.
pub fn refuse_oversized(request: &DowncallMessage) -> Result<(), String> {
    checked_payload_len(request.bytes().len())
        .map(drop)
        .map_err(|reason| format!("Service yielded a value the block cannot receive: {reason}"))
}

/// What the guest answered one yield with.
pub struct YieldAnswer {
    pub reply: YieldReply,
    /// The yield, counted from `0` at the invocation's first one the guest
    /// was sent. A `block` Fault carries it, so the guest knows which of its
    /// blocks failed.
    pub seq: u32,
}

/// Host-initiated re-entry into the in-flight guest instance to run a
/// yielded block.
///
/// Each open Call has a `frame`, counted from `0` at the outermost.
/// `yield_to_block` sends `request`, a yield downcall to the block of the
/// open Call its frame names, and returns the decoded Yield Reply,
/// `Unsupported` arm included, with the number of the yield, or a `Trap` —
/// surfaced through the frontend's trap-error mapping — when the re-entry
/// traps, the guest returns an empty or unframeable result, or a message
/// exceeds the message cap.
pub trait Yielder {
    /// The frame of the Call this Yielder was lent for.
    fn frame(&self) -> u32;

    fn yield_to_block(&mut self, request: DowncallMessage) -> Result<YieldAnswer, Trap>;
}
