//! The guest-supplied block as a receiver observes it.
//!
//! When a guest call site supplies a block, the dispatch frame hands
//! the receiver a `Yielder` in the `block` parameter; each `call` is a
//! synchronous yield round-trip into the in-flight guest. A `Yielder`
//! borrows its dispatch frame, so it cannot outlive the dispatch —
//! where the Ruby frontend refuses an escaped Yielder at runtime, this
//! API makes the escape a compile error.

use std::fmt;

use kobako_runtime::error::Trap;
use kobako_runtime::yielder::{
    UNSUPPORTED_YIELD_MESSAGE, YieldAnswer, Yielder as RawYielder, refuse_oversized,
};
#[cfg(test)]
use kobako_transport::envelope::Downcall;
use kobako_transport::envelope::{DowncallMessage, OkValue, YieldReply};

use crate::receiver::{Fault, FaultKind};

/// A yield round-trip that did not come back with a plain value.
///
/// `From<YieldError> for Fault` lets a receiver propagate with `?`; the
/// dispatch frame gives each variant its contractual meaning, so a
/// receiver only ever needs to stop and hand the error up.
///
/// Non-exhaustive because a receiver matches it to recover, and the
/// yield-outcome kinds grow append-only; keep a wildcard arm.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum YieldError {
    /// The guest block left with `break` or `return`: the receiver unwinds,
    /// and the dispatch answers the guest with a break, which continues
    /// that exit, no matter what the receiver returns after this.
    Break,
    /// The block body raised, or its value could not ride the wire.
    /// The receiver observes it at the yield site and may recover or
    /// propagate, after later yields too: `seq` is the yield it failed,
    /// by which the guest finds the exception its block raised. Yields are
    /// counted within one invocation, so a failure kept past its own names
    /// another's yield, or none.
    Failure {
        name: String,
        message: String,
        seq: u32,
    },
    /// The re-entry itself failed — the guest trapped mid-block or
    /// answered with malformed Yield Reply bytes.
    Aborted(String),
    /// Yield arguments the host cannot write, or past the message cap, so
    /// the round-trip never started and the block never ran. The receiver
    /// may recover, or propagate it as its own failure.
    Refused(String),
    /// The guest supports no block, so the block never ran. The receiver
    /// may recover, or propagate it as its own failure.
    Unsupported(String),
}

impl fmt::Display for YieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            YieldError::Break => f.write_str("guest block break crossed the receiver"),
            YieldError::Failure { name, message, .. } => write!(f, "{name}: {message}"),
            YieldError::Aborted(message)
            | YieldError::Refused(message)
            | YieldError::Unsupported(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for YieldError {}

impl From<YieldError> for Fault {
    /// A propagated `Failure` is the guest's own block failing, so it
    /// answers on the `block` category — the guest continues the
    /// exception it raised rather than hearing that a Service failed.
    /// A propagated `Refused` or `Unsupported` is a yield that never ran,
    /// which the receiver chose to answer with, so it answers on `runtime`,
    /// as an answer the receiver cannot write does. The rest are the
    /// exchange itself going wrong: a propagated `Break` never reaches the
    /// guest at all, since the dispatch answers with a break first.
    fn from(err: YieldError) -> Self {
        let (kind, seq) = match err {
            YieldError::Failure { seq, .. } => (FaultKind::Block, Some(seq)),
            YieldError::Refused(_) | YieldError::Unsupported(_) => (FaultKind::Runtime, None),
            _ => (FaultKind::Internal, None),
        };
        Fault {
            seq,
            ..Fault::new(kind, err.to_string())
        }
    }
}

// @behavior T-255
/// Host-side stand-in for the guest block of one dispatch frame.
///
/// It is lent for that frame alone, so a Service cannot keep it for a
/// later dispatch:
///
/// ```compile_fail
/// use std::cell::RefCell;
///
/// use kobako::{Fault, Handles, OkMessage, Receiver, Yielder};
///
/// thread_local! {
///     static KEPT: RefCell<Option<&'static mut Yielder<'static>>> = const { RefCell::new(None) };
/// }
///
/// struct Keeper;
///
/// impl Receiver for Keeper {
///     fn call(
///         &self,
///         _method: &str,
///         _payload: &[u8],
///         block: Option<&mut Yielder<'_>>,
///         _handles: &Handles<'_>,
///     ) -> Result<OkMessage, Fault> {
///         KEPT.with(|cell| *cell.borrow_mut() = block);
///         Ok(OkMessage::from(&[][..]))
///     }
/// }
/// ```
pub struct Yielder<'y> {
    raw: &'y mut dyn RawYielder,
    broken: bool,
    /// Every trap a yield failed with, beside the fault a receiver
    /// propagates it as: rescuing one does not make it the receiver's own.
    traps: Vec<(Trap, Fault)>,
}

impl<'y> Yielder<'y> {
    pub(crate) fn new(raw: &'y mut dyn RawYielder) -> Self {
        Yielder {
            raw,
            broken: false,
            traps: Vec::new(),
        }
    }

    /// Run the guest block once with `args` and return its value.
    ///
    /// The value arrives as payload bytes in the guest's schema: a Handle
    /// inside it stays a token until the receiver resolves its id through
    /// `Handles` — the explicit spelling of the Ruby frontend's
    /// automatic restore at the yield site.
    ///
    /// A `break` or `return` leaving the block ends the receiver call:
    /// this returns `YieldError::Break`, and the Call answers the exit
    /// whatever the receiver returns. A later call still runs the block,
    /// as a yield from a Ruby `ensure` does.
    pub fn call_payload(&mut self, args: &[u8]) -> Result<OkValue, YieldError> {
        let request = self.request(|message| message.extend_from_slice(args));
        self.send(request)
    }

    /// The request that runs the guest block with the arguments `args`
    /// writes after what the message already holds.
    pub(crate) fn request(&self, args: impl FnOnce(&mut Vec<u8>)) -> DowncallMessage {
        DowncallMessage::yield_to(self.raw.frame(), args)
    }

    /// Run the guest block once with `request`.
    pub(crate) fn send(&mut self, request: DowncallMessage) -> Result<OkValue, YieldError> {
        refuse_oversized(&request).map_err(YieldError::Refused)?;
        let YieldAnswer { reply, seq } = self.raw.yield_to_block(request).map_err(|trap| {
            let error = YieldError::Aborted(trap.to_string());
            let fault = Fault::from(error.clone());
            if self.trap_of(&fault).is_none() {
                self.traps.push((trap, fault));
            }
            error
        })?;
        match reply {
            YieldReply::Ok(body) => Ok(body),
            YieldReply::Break => {
                self.broken = true;
                Err(YieldError::Break)
            }
            YieldReply::Error(record) => Err(YieldError::Failure {
                name: record.name,
                message: record.message,
                seq,
            }),
            YieldReply::Unsupported(_) => {
                Err(YieldError::Unsupported(UNSUPPORTED_YIELD_MESSAGE.into()))
            }
        }
    }

    /// Whether a block exit unwound the receiver, read by the dispatch
    /// frame once the receiver returns.
    pub(crate) fn broken(&self) -> bool {
        self.broken
    }

    /// The trap a yield failed with, when `fault` is that failure as the
    /// receiver propagated it; read by the dispatch frame once the receiver
    /// returns.
    pub(crate) fn trap_of(&self, fault: &Fault) -> Option<&Trap> {
        self.traps
            .iter()
            .find_map(|(trap, failure)| (failure == fault).then_some(trap))
    }
}

/// A raw yielder answering from a canned script, recording what the
/// `Yielder` sent into the guest — for the tests that drive a yield without
/// a guest.
#[cfg(test)]
pub(crate) struct RepliesFromScript {
    replies: std::collections::VecDeque<Result<YieldReply, Trap>>,
    pub(crate) args: Vec<Vec<u8>>,
    pub(crate) frames: Vec<u32>,
}

#[cfg(test)]
impl RepliesFromScript {
    /// The frame this double stands in for, apart from `0` so a yield that
    /// names no frame shows.
    const FRAME: u32 = 3;

    pub(crate) fn new(replies: Vec<Result<YieldReply, Trap>>) -> Self {
        RepliesFromScript {
            replies: replies.into(),
            args: Vec::new(),
            frames: Vec::new(),
        }
    }

    /// A script whose every yield is answered.
    #[cfg(feature = "msgpack")]
    pub(crate) fn from_replies(replies: Vec<YieldReply>) -> Self {
        Self::new(replies.into_iter().map(Ok).collect())
    }
}

#[cfg(test)]
impl RawYielder for RepliesFromScript {
    fn frame(&self) -> u32 {
        Self::FRAME
    }

    fn yield_to_block(&mut self, request: DowncallMessage) -> Result<YieldAnswer, Trap> {
        let seq = u32::try_from(self.args.len()).expect("a script is short");
        let Ok(Downcall::Yield { frame, args }) = Downcall::decode(request.bytes()) else {
            panic!("a Yielder is handed a yield downcall");
        };
        self.frames.push(frame);
        self.args.push(args.to_vec());
        self.replies
            .pop_front()
            .expect("script exhausted")
            .map(|reply| YieldAnswer { reply, seq })
    }
}

#[cfg(test)]
mod tests {
    use kobako_transport::abi::MAX_MESSAGE_LEN;
    use kobako_transport::envelope::ErrorRecord;

    use super::*;

    // A receiver's Yielder borrows its own dispatch frame, so the block it
    // runs is always the one its Call carried.
    // @behavior T-092
    #[test]
    fn a_yield_names_the_frame_its_yielder_was_lent_for() {
        let mut raw = RepliesFromScript::new(vec![Ok(YieldReply::Ok(Vec::new().into()))]);
        Yielder::new(&mut raw).call_payload(&[]).unwrap();

        assert_eq!(
            raw.frames,
            vec![3],
            "a yield through call_payload must name the frame its Yielder was lent for"
        );
    }

    // @behavior T-085
    #[test]
    fn call_payload_ships_the_bytes_it_was_handed_and_returns_the_ok_body() {
        let mut raw = RepliesFromScript::new(vec![Ok(YieldReply::Ok(vec![0x2a].into()))]);
        let mut block = Yielder::new(&mut raw);

        let body = block.call_payload(&[0x15]).unwrap();

        assert_eq!(
            (body.to_vec(), raw.args),
            (vec![0x2a], vec![vec![0x15]]),
            "a yield through call_payload must ride the host's own bytes in both \
             directions, since the schema is the host's"
        );
    }

    // @behavior T-089
    #[test]
    fn break_is_recorded_for_the_dispatch_frame() {
        let mut raw = RepliesFromScript::new(vec![Ok(YieldReply::Break)]);
        let mut block = Yielder::new(&mut raw);

        assert_eq!(block.call_payload(&[]), Err(YieldError::Break));
        assert!(
            block.broken(),
            "a block exit must be recorded for the dispatch frame to answer with a break"
        );
    }

    // @behavior T-094
    #[test]
    fn the_error_arm_surfaces_the_records_name_and_message() {
        let record = YieldReply::Error(ErrorRecord {
            name: "LocalJumpError".into(),
            message: "boom".into(),
            backtrace: vec!["(eval):1".into()],
        });
        let mut raw = RepliesFromScript::new(vec![Ok(record)]);
        let mut block = Yielder::new(&mut raw);

        assert_eq!(
            block.call_payload(&[]),
            Err(YieldError::Failure {
                name: "LocalJumpError".into(),
                message: "boom".into(),
                seq: 0,
            }),
            "a block that raised must reach the receiver as its own error name and message"
        );
    }

    // @behavior T-278
    #[test]
    fn a_yield_the_guest_does_not_serve_fails_at_the_yield_site() {
        let refusal = YieldReply::Unsupported(kobako_transport::envelope::Unsupported::new("no"));
        let mut raw = RepliesFromScript::new(vec![Ok(refusal)]);
        let mut block = Yielder::new(&mut raw);

        assert!(
            matches!(block.call_payload(&[]), Err(YieldError::Unsupported(_))),
            "a yield answered as unsupported through call_payload must reach the receiver \
             as its own refusal rather than an aborted re-entry"
        );
    }

    // @behavior T-165
    #[test]
    fn trap_during_re_entry_aborts() {
        let mut raw = RepliesFromScript::new(vec![Err(Trap::Timeout("deadline".into()))]);
        let mut block = Yielder::new(&mut raw);

        assert!(
            matches!(block.call_payload(&[]), Err(YieldError::Aborted(_))),
            "a guest that trapped mid-block must abort the yield rather than answer it"
        );
    }

    // @behavior T-399
    #[test]
    fn a_trap_a_receiver_rescued_is_still_known_after_another_yield_failed() {
        let mut raw = RepliesFromScript::new(vec![
            Err(Trap::Timeout("first".into())),
            Err(Trap::Timeout("second".into())),
        ]);
        let mut block = Yielder::new(&mut raw);
        let first = Fault::from(block.call_payload(&[]).unwrap_err());
        let second = Fault::from(block.call_payload(&[]).unwrap_err());

        assert_eq!(
            [&first, &second].map(|fault| block.trap_of(fault).map(ToString::to_string)),
            [&first, &second].map(|fault| Some(fault.message.clone())),
            "a receiver returning the failure of its first yield, after rescuing the failure of a \
             second, must still fail as the trap that yield failed with"
        );
    }

    // Two blocks raising alike are told apart by nothing but their yields.
    // @behavior T-402
    #[test]
    fn a_block_failure_let_go_after_a_later_one_names_its_own_yield() {
        let error_reply = || {
            Ok(YieldReply::Error(ErrorRecord {
                name: "ArgumentError".into(),
                message: "bad".into(),
                backtrace: Vec::new(),
            }))
        };
        let mut raw = RepliesFromScript::new(vec![error_reply(), error_reply()]);
        let mut block = Yielder::new(&mut raw);
        let faults = [(); 2].map(|()| Fault::from(block.call_payload(&[]).unwrap_err()));

        assert_eq!(
            faults.map(|fault| (fault.kind, fault.seq)),
            [(FaultKind::Block, Some(0)), (FaultKind::Block, Some(1))],
            "a receiver returning a block failure it rescued before yielding again must answer \
             with the yield that failure came from, not the newest"
        );
    }

    // @behavior T-396
    #[test]
    fn arguments_past_the_message_cap_are_refused_before_the_block_runs() {
        let mut raw = RepliesFromScript::new(vec![Ok(YieldReply::Ok(Vec::new().into()))]);
        let answer = Yielder::new(&mut raw).call_payload(&vec![0; MAX_MESSAGE_LEN]);

        assert!(
            matches!(answer, Err(YieldError::Refused(_))) && raw.args.is_empty(),
            "a receiver yielding arguments past the message cap through Yielder::call_payload \
             must meet YieldError::Refused, the block never having run"
        );
    }

    // @behavior T-184
    #[test]
    fn a_yield_error_folds_to_the_category_that_names_whose_failure_it_is() {
        let failure = YieldError::Failure {
            name: "LocalJumpError".into(),
            message: "crossed".into(),
            seq: 0,
        };
        let fault = Fault::from(failure);
        assert_eq!(
            fault.kind,
            FaultKind::Block,
            "a propagated block failure is the guest's own, so it must not answer under a \
             category that says a Service failed"
        );
        assert_eq!(
            fault.message, "LocalJumpError: crossed",
            "the class travels with the message for a guest holding no exception to continue"
        );
        for exchange_failure in [YieldError::Break, YieldError::Aborted("gone".into())] {
            assert_eq!(
                Fault::from(exchange_failure).kind,
                FaultKind::Internal,
                "a yield that never delivered a block outcome is the exchange failing, not a \
                 Service and not the block"
            );
        }
    }
}
