//! Engine-neutral guest→host dispatch contract, free of any `magnus`
//! dependency.
//!
//! The runtime decodes the Envelope and hands a handler the routed
//! `Call` — target, method, block flag, and the payload bytes it never
//! reads — then expects an `Answer` back. What the handler *is* — a Ruby
//! Proc, a Rust closure — is the frontend's concern; the runtime only sees
//! this trait.

use std::fmt;

use crate::yielder::Yielder;
use kobako_transport::envelope::{Call, CallReply, Fault, FaultKind};

/// The `Fault` a service's answer that cannot be written becomes, naming
/// `reason`: only the service can change what it answered, so the guest
/// reads it as the service's failure.
pub fn unwritable_answer(reason: impl fmt::Display) -> Fault {
    Fault::new(
        FaultKind::Runtime,
        format!("Sandbox could not write the Service's answer: {reason}"),
    )
}

/// Host-side handler for a guest→host dispatch.
///
/// `dispatch` receives the decoded Call plus a `Yielder` for re-entering
/// the in-flight guest when a Service method yields to a block, and returns
/// the Answer — or an error when the handler itself failed, in which case
/// the runtime walks its 0-return wire-fault path. The bound handler is
/// contracted to fold application failures into the Reply's fault arm, so
/// an error signals that the handler raised rather than a normal dispatch
/// outcome. It carries the exception the host kept, for the run's trace,
/// or `None` for what is no exception, as a `throw`.
///
/// The `Call` borrows the buffer the runtime decoded, so a handler passes
/// the payload onward without copying it first.
pub trait DispatchHandler: Send + Sync {
    fn dispatch(
        &self,
        call: Call<'_>,
        yielder: &mut dyn Yielder,
    ) -> Result<Answer, Option<Exception>>;

    /// Whether the host gave up on this invocation, as when one of its
    /// callbacks raised something meant for the host rather than the
    /// guest. The engine ends the invocation at the next host call it
    /// answers, so the guest cannot go on as if it had been answered.
    fn abandoned(&self) -> bool {
        false
    }
}

/// What a handler answers one Call with: the Reply the guest reads, and
/// the failure behind a fault as the host knows it. The failure never
/// reaches the guest; the run's trace carries it, since the wire's fault
/// names no class.
#[non_exhaustive]
pub struct Answer {
    pub reply: CallReply,
    pub exception: Option<Exception>,
}

impl Answer {
    /// An answer that failed in no way the host would record.
    pub fn new(reply: CallReply) -> Self {
        Self {
            reply,
            exception: None,
        }
    }

    /// An answer whose fault came from `exception`.
    pub fn with_exception(reply: CallReply, exception: Exception) -> Self {
        Self {
            reply,
            exception: Some(exception),
        }
    }
}

/// A service's failure as its host names it: a class and a message, both
/// opaque to the runtime.
#[non_exhaustive]
#[derive(Debug)]
pub struct Exception {
    pub class: String,
    pub message: String,
}

impl Exception {
    pub fn new(class: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            class: class.into(),
            message: message.into(),
        }
    }
}
