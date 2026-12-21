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

use crate::error::Trap;

/// The failure a frontend raises for a yield the guest binary answers
/// `Unsupported`, worded by the host, since the guest's own message is not
/// one a host app should be shown.
pub const UNSUPPORTED_YIELD_MESSAGE: &str =
    "the Sandbox runtime does not support yielding to a block";

/// Host-initiated re-entry into the in-flight guest instance to run a
/// yielded block.
///
/// Each open Call has a `frame`, counted from `0` at the outermost.
/// `yield_to_block` sends `request`, a yield downcall to the block of the
/// open Call its frame names, and returns the decoded Yield Reply,
/// `Unsupported` arm included, or a `Trap` — surfaced through the
/// frontend's trap-error mapping — when the re-entry traps, the guest
/// returns an empty or unframeable result, or a payload exceeds the
/// 16 MiB cap.
pub trait Yielder {
    /// The frame of the Call this Yielder was lent for.
    fn frame(&self) -> u32;

    fn yield_to_block(&mut self, request: DowncallMessage) -> Result<YieldReply, Trap>;
}
