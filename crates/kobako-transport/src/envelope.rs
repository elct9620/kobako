//! The Envelope — the fixed-layout outer frame of every host↔guest
//! message.
//!
//! Routing and outcome attribution live here; everything a resolved method
//! consumes rides through as an opaque `payload` this layer never reads. A
//! tier that only routes messages therefore needs no payload codec at all,
//! and the one an assembly does use is its own choice.
//!
//! A decoded Call or Upcall borrows the buffer it came from, so a dispatched
//! payload reaches its reader as a view rather than a copy. Every other
//! message copies what it holds at decode.
//!
//! Every answer is exhaustive. Each arm is a tag byte the wire layout
//! fixes, so an answer's set grows only with an ABI version — and when it
//! does, a peer that has not been taught the new arm should fail to
//! compile rather than fall into a wildcard and answer a message it
//! cannot read. Three kinds of type are the exception, because a reader
//! answers what it predates instead of refusing it: a request reads an
//! unassigned tag as unknown, a Fault's category degrades, and a
//! Preamble skips an advisory record of a kind it does not know.
//!
//! This layer has one implementation, so its `golden_layout_*` tests are
//! what hold it to the wire layout. They spell each tag as the literal
//! byte the layout fixes, never as the constant beside it: a golden
//! written from the constant compares the implementation to itself.

pub(crate) mod bytes;
pub mod call;
pub mod compile_reply;
pub mod downcall_message;
pub mod error_record;
pub mod fault;
pub mod name;
pub mod ok_message;
pub mod outcome;
pub mod preamble;
pub mod reply;
pub mod request;
pub mod run;
pub mod span;
pub(crate) mod tag;
pub mod unsupported;

pub use call::{Call, CallMessage, Target, MAX_HANDLE_ID};
pub use compile_reply::CompileReply;
pub use downcall_message::DowncallMessage;
pub use error_record::{
    ErrorRecord, BOOT_ERROR, BYTECODE_ERROR, NO_MEMORY_ERROR, NO_SERVICE_ERROR, SANDBOX_ERROR,
    SERVICE_ARGUMENT_ERROR, SERVICE_ERROR, TRANSPORT_ERROR, UNDEFINED_ENTRYPOINT_ERROR,
    UNSUPPORTED_FLAG_ERROR,
};
pub use fault::{Fault, FaultKind};
pub use ok_message::{OkMessage, OkValue};
pub use outcome::{Origin, Outcome, Panic};
pub use preamble::{Bindings, Flag, Preamble, Snippet, Snippets};
pub use reply::{CallReply, YieldReply};
pub use request::{Downcall, UnknownTag, Upcall};
pub use run::Run;
pub use span::{FieldValue, SpanEntry, SpanExit};
pub use unsupported::Unsupported;

use std::fmt;
use std::num::TryFromIntError;

/// A message that does not conform to the Envelope layout, as decoding
/// finds it.
///
/// The reason is a fixed string because every case is a wire violation the
/// receiving side rejects rather than a condition a caller recovers from by
/// inspecting it; it stays behind `message` so a later reason can carry more
/// than a literal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeError(&'static str);

impl DecodeError {
    pub const fn new(message: &'static str) -> Self {
        DecodeError(message)
    }

    pub fn message(&self) -> &str {
        self.0
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for DecodeError {}

/// A message the Envelope layout cannot carry: a field or a count longer
/// than the `u32` that prefixes it. Such a message is past every message
/// cap as well, since the ABI names a message's length in a `u32` too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodeError;

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a field is longer than the u32 that prefixes it")
    }
}

impl std::error::Error for EncodeError {}

/// A length or a count that does not fit its `u32` prefix, as narrowing it
/// reports.
impl From<TryFromIntError> for EncodeError {
    fn from(_: TryFromIntError) -> Self {
        EncodeError
    }
}
