//! Host side of the `upcall` and `preamble` imports: hand the guest's Call
//! to the bound `DispatchHandler` and hand its Reply back to the guest, or
//! hand it the Invocation's Preamble. A request under a tag the host does
//! not serve is answered as unsupported, so a guest asking for a later
//! operation can fall back.
//!
//! A failure lands on whoever is answerable for it, and always says why.
//! A trap the guest raises during a callback into it ends the invocation
//! as that trap. A Call the host could not answer is answered as an
//! internal failure naming why, and an answer too large for a message as
//! the service's own failure. Only an answer that cannot be handed to the
//! guest at all ends the invocation, as a trap naming why.

use std::sync::Arc;

use kobako_transport::envelope::{
    Call, CallReply, DowncallMessage, Fault, FaultKind, SANDBOX_ERROR, Target, Unsupported, Upcall,
    YieldReply,
};

use super::cap::{TooLarge, checked_payload_len, reason_of, within_cap};
use super::instrument::Spans;
use super::{DowncallError, GuestInstance, INCOMPATIBLE_RUNTIME_MESSAGE};
use crate::dispatch::{Answer, DispatchHandler, Exception, unwritable_answer};
use crate::error::Trap;
use crate::sched::FatalSignal;
use crate::trace::{self, ARGUMENTS, EXCEPTION, Key, RESULT, Span, Value};
use crate::yielder::{YieldAnswer, Yielder};
use crate::{sched, snapshot};

/// The state of the Calls open on one instance: who answers them, how many
/// stand open, how many yields the guest was sent, and the first trap a
/// callback into the guest raised. The guest counts the Calls it has open
/// and the yields it was sent the same way.
pub struct Calls<F> {
    on_dispatch: Option<Arc<dyn DispatchHandler>>,
    open: u32,
    yields: u32,
    reentry_trap: Option<F>,
    spans: Spans,
}

impl<F> Default for Calls<F> {
    fn default() -> Self {
        Self {
            on_dispatch: None,
            open: 0,
            yields: 0,
            reentry_trap: None,
            spans: Spans::default(),
        }
    }
}

impl<F> Calls<F> {
    /// Have `handler` answer the Calls on this instance.
    pub fn bind(&mut self, handler: Arc<dyn DispatchHandler>) {
        self.on_dispatch = Some(handler);
    }

    /// Take the signal pending on the run as a host call returns to it, as
    /// Linux's `syscall_exit_to_user_mode` does on a system call's return,
    /// and answer why the run stops there. The host giving the invocation up
    /// is its interrupt, so it is read after the caps, in
    /// `sched::fatal_signal`'s order.
    pub fn syscall_exit_to_user_mode(&self) -> Option<FatalSignal> {
        sched::exit_to_user_mode_loop()
            .or_else(|| self.abandoned().then_some(FatalSignal::Interrupt))
    }

    fn abandoned(&self) -> bool {
        self.on_dispatch
            .as_ref()
            .is_some_and(|handler| handler.abandoned())
    }
}

/// How a host import, the upcall or the Preamble's, ends an invocation
/// instead of answering.
pub enum ImportEnd<F> {
    /// The guest trapped during a callback into it.
    Fault(F),
    /// The run is to stop as the import returns: past a cap, or given up by
    /// its host.
    Stopped(FatalSignal),
    /// The answer could not be handed to the guest, naming why.
    Unwritable(&'static str),
}

/// The Yielder of one upcall's frame, built over that frame's guest, so nested
/// dispatch frames each carry their own and stack on the call stack with no
/// shared slot.
struct FrameYielder<'a, G> {
    guest: &'a mut G,
    frame: u32,
}

impl<G: GuestInstance> Yielder for FrameYielder<'_, G> {
    fn frame(&self) -> u32 {
        self.frame
    }

    fn yield_to_block(&mut self, request: DowncallMessage) -> Result<YieldAnswer, Trap> {
        // Read before the block runs, since the block may yield in turn.
        let seq = self.guest.calls().yields;
        // A yield opens under its frame's `service:call`, the innermost span
        // open as the service yields.
        let content = trace::records_content();
        let arguments = content.then(|| trace::wire_field(ARGUMENTS, request.body()));
        let span = Span::enter("service:yield", arguments.as_slice());
        // The block is the guest's own code, so the run runs again for it
        // inside the service's pause.
        // A block the guest trapped in fails the yield as the trap that
        // ends the run, so the service meets the cap that fired.
        let result = sched::resume(|| drive_yield(self.guest, &request))
            .map_err(|msg| self.ending_trap(msg));
        let block_answered = result.is_ok();
        let reply = result.and_then(block_answer);
        // A block that raised closes its span with the exception, as does a
        // yield the guest does not serve, and one whose answer the host
        // cannot read closes with the sandbox's failure. A yield that failed
        // before its block answered drops it, closing it as forced: one the
        // run ended, and one that failed on the host's side, which the guest
        // goes on from.
        if let Some(span) = span {
            match &reply {
                Ok(YieldReply::Error(record)) => span.exit(&[(
                    EXCEPTION,
                    Value::exception(record.name.as_str(), record.message.as_str()),
                )]),
                Ok(YieldReply::Unsupported(_)) => {
                    span.exit(&[(EXCEPTION, Value::exception("YieldError", "Unsupported"))])
                }
                Ok(YieldReply::Ok(value)) if content => {
                    span.exit(&[trace::wire_field(RESULT, value)])
                }
                Ok(_) => span.exit(&[]),
                Err(trap) if block_answered => {
                    span.exit(&[(EXCEPTION, Value::exception(SANDBOX_ERROR, trap.to_string()))])
                }
                Err(_) => drop(span),
            }
        }
        reply.map(|reply| YieldAnswer { reply, seq })
    }
}

impl<G: GuestInstance> FrameYielder<'_, G> {
    /// The trap a failed yield ends the run with: the one the guest raised
    /// in its block, or `reason` for a yield that failed on the host's side.
    /// The service meets it before the run settles, so the budget attributes
    /// it here.
    fn ending_trap(&mut self, reason: &str) -> Trap {
        match self.guest.calls().reentry_trap.take() {
            Some(fault) => {
                let kind = self.guest.trap_of(&fault);
                let trap = snapshot::attributed_trap(kind, self.guest.memory_budget());
                self.guest.calls().reentry_trap = Some(fault);
                trap
            }
            None => Trap::Other(reason.to_string()),
        }
    }
}

/// What a `service:call` entry carries: the target, a Handle by its id, and
/// the method, then the arguments for a run recording `content`.
fn call_payload(call: &Call<'_>, content: bool) -> Vec<(Key, Value)> {
    let target = match call.target {
        Target::Path(path) => Value::text(path),
        Target::Handle(id) => Value::Integer(i64::from(id)),
    };
    let mut payload = vec![
        (Key::Borrowed("target"), target),
        (Key::Borrowed("method"), Value::text(call.method)),
    ];
    payload.extend(content.then(|| trace::wire_field(ARGUMENTS, call.payload)));
    payload
}

/// Answer one `upcall`, whose `request` the Wasm Driver read from the guest
/// or names why it could not, with the Reply the Wasm Driver hands the guest,
/// or what ends the invocation instead.
pub fn handle<G: GuestInstance>(
    guest: &mut G,
    request: Result<Vec<u8>, String>,
) -> Result<Vec<u8>, ImportEnd<G::Fault>> {
    let reply = reply_to(guest, request)
        .or_else(|reason| {
            CallReply::Fault(Fault::new(FaultKind::Internal, reason))
                .encode()
                .map_err(reason_of)
        })
        .map_err(ImportEnd::Unwritable)?;
    may_answer(guest)?;
    Ok(reply)
}

/// Answer one `preamble` call with `preamble`, the Invocation's Preamble
/// bytes, for the Wasm Driver to hand the guest. Each call hands the same
/// bytes afresh, so the guest may ask as often as it likes.
pub fn hand_preamble<'a, G: GuestInstance>(
    guest: &mut G,
    preamble: &'a [u8],
) -> Result<&'a [u8], ImportEnd<G::Fault>> {
    may_answer(guest)?;
    Ok(preamble)
}

/// Whether an import may answer, or what ends the invocation instead: a trap
/// a callback raised comes first, then a run that is to stop.
fn may_answer<G: GuestInstance>(guest: &mut G) -> Result<(), ImportEnd<G::Fault>> {
    if let Some(trap) = guest.calls().reentry_trap.take() {
        return Err(ImportEnd::Fault(trap));
    }
    match guest.calls().syscall_exit_to_user_mode() {
        Some(signal) => Err(ImportEnd::Stopped(signal)),
        None => Ok(()),
    }
}

/// The bytes of a service's `reply`, held to the message cap. An answer past
/// it is the service's to change, as any other answer the host cannot write
/// is: the service's call fails with why.
fn reply_bytes(reply: CallReply) -> Result<Vec<u8>, Fault> {
    reply
        .encode()
        .map_err(reason_of)
        .and_then(within_cap)
        .map_err(unwritable_answer)
}

/// The encoded reply to the guest's request.
fn reply_to<G: GuestInstance>(
    guest: &mut G,
    request: Result<Vec<u8>, String>,
) -> Result<Vec<u8>, String> {
    let req_bytes = request?;
    // The endpoint decodes the Envelope, here and in `FrameYielder`, so
    // the frontend never sees a frame; the payload inside it stays bytes
    // the whole way through.
    // A span request is recorded here and never reaches the host app, so
    // it needs no handler bound.
    let call = match Upcall::decode(&req_bytes) {
        Ok(Upcall::Call(call)) => call,
        Ok(Upcall::SpanEntry(entry)) => {
            let calls = guest.calls();
            return Ok(calls
                .spans
                .enter(calls.open, entry)
                .encode()
                .map_err(reason_of)?);
        }
        Ok(Upcall::SpanExit(exit)) => {
            let calls = guest.calls();
            return Ok(calls
                .spans
                .exit(calls.open, &exit)
                .encode()
                .map_err(reason_of)?);
        }
        Ok(_) => {
            let refusal = Unsupported::new("the host does not serve this request");
            return Ok(CallReply::Unsupported(refusal)
                .encode()
                .map_err(reason_of)?);
        }
        Err(_) => {
            return Err(
                "the guest sent a malformed Call envelope — please report this as a kobako bug"
                    .to_string(),
            );
        }
    };

    // A frontend always installs the dispatch handler before invoking the
    // runtime, so reaching this branch indicates a misuse rather than a
    // normal control path.
    let handler = guest
        .calls()
        .on_dispatch
        .clone()
        .ok_or("a Sandbox callback fired outside an active invocation — please report this as a kobako bug")?;

    // A frame-scoped yielder lends the guest to the handler. The borrow ends
    // with the block, freeing it for `write_reply`; nested dispatch frames
    // each build their own, so the LIFO re-entry lives on the stack.
    let frame = {
        let calls = guest.calls();
        calls.open += 1;
        calls.open - 1
    };
    // A service is the host app's code, so the run pauses while it answers.
    // A handler that raised closes its span with the exception the host
    // kept, as the run's root does, or as forced for what is no exception.
    // An answer the host cannot write closes it as the sandbox's failure,
    // with the reason the guest reads in the answer's place.
    let content = trace::records_content();
    let span = Span::enter("service:call", &call_payload(&call, content));
    let answer = {
        let mut yielder = FrameYielder { guest, frame };
        sched::pause(|| handler.dispatch(call, &mut yielder))
    };
    guest.calls().open -= 1;
    let mut result = None;
    let (answer, exception) = match answer {
        Ok(Answer { reply, exception }) => {
            if let (true, CallReply::Ok(value)) = (content, &reply) {
                result = Some(trace::wire_field(RESULT, value));
            }
            match reply_bytes(reply) {
                Ok(bytes) => (Ok(bytes), exception),
                Err(fault) => {
                    let failure = Exception::new(SANDBOX_ERROR, fault.message.as_str());
                    (
                        CallReply::Fault(fault)
                            .encode()
                            .map_err(|err| reason_of(err).to_owned()),
                        Some(failure),
                    )
                }
            }
        }
        Err(exception) => (
            Err("a Sandbox callback raised an exception instead of returning a fault — please report this as a kobako bug".to_string()),
            exception,
        ),
    };
    if let Some(span) = span {
        match (&exception, &answer) {
            (Some(exception), _) => span.exit(&[(EXCEPTION, Value::from(exception))]),
            (None, Ok(_)) => span.exit(result.as_slice()),
            (None, Err(_)) => drop(span),
        }
    }
    answer
}

/// Keep a trap the guest raised during a callback into it for the upcall to
/// end the invocation with, and answer the callback's own reason.
fn keep_trap<G: GuestInstance>(
    guest: &mut G,
    trap: G::Fault,
    reason: &'static str,
) -> &'static str {
    guest.calls().reentry_trap.get_or_insert(trap);
    reason
}

/// A guest that has already trapped is not called again.
fn refuse_after_trap<G: GuestInstance>(guest: &mut G) -> Result<(), &'static str> {
    match guest.calls().reentry_trap {
        Some(_) => Err("the Sandbox already trapped during this invocation"),
        None => Ok(()),
    }
}

/// Run the guest's block for the yield `request` names, answering the list it
/// answered with, or why the host could not read it. Its request is held to
/// the message cap before the guest is handed it, and only a request handed
/// over counts as a yield, since the guest counts what reaches it.
fn drive_yield<G: GuestInstance>(
    guest: &mut G,
    request: &DowncallMessage,
) -> Result<Result<Vec<u8>, TooLarge>, &'static str> {
    checked_payload_len(request.bytes().len())?;
    refuse_after_trap(guest)?;
    let calls = guest.calls();
    calls.yields = calls.yields.wrapping_add(1);
    match guest
        .downcall(request.bytes())
        .ok_or(INCOMPATIBLE_RUNTIME_MESSAGE)?
    {
        Ok(answer) => Ok(Ok(answer)),
        Err(DowncallError::Trapped(trap)) => Err(keep_trap(
            guest,
            trap,
            "the Sandbox trapped while invoking a block",
        )),
        Err(DowncallError::Unread(err)) => Ok(Err(err)),
    }
}

/// The answer the guest's block handed back, or the trap of an answer the
/// host cannot read.
fn block_answer(answer: Result<Vec<u8>, TooLarge>) -> Result<YieldReply, Trap> {
    let reply = answer.map_err(|err| Trap::Other(err.reason("block result")))?;
    if reply.is_empty() {
        return Err(Trap::Other(
            "the Sandbox returned an empty block result".to_string(),
        ));
    }
    YieldReply::decode(reply).map_err(|err| Trap::Other(err.to_string()))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kobako_transport::abi::MAX_MESSAGE_LEN;
    use kobako_transport::envelope::{DowncallMessage, OkMessage, YieldReply};

    use super::{Calls, FrameYielder};
    use crate::endpoint::{DowncallError, GuestInstance, TooLarge};
    use crate::error::Trap;
    use crate::memcg::MemoryBudget;
    use crate::yielder::Yielder;

    /// An instance whose guest trapped in a block after its budget refused a
    /// growth.
    struct TrapsAfterRefusal {
        calls: Calls<String>,
        budget: Arc<MemoryBudget>,
    }

    impl GuestInstance for TrapsAfterRefusal {
        type Fault = String;

        fn calls(&mut self) -> &mut Calls<String> {
            &mut self.calls
        }

        fn downcall(&mut self, _request: &[u8]) -> Option<Result<Vec<u8>, DowncallError<String>>> {
            None
        }

        fn trap_of(&mut self, fault: &String) -> Trap {
            Trap::Other(fault.clone())
        }

        fn memory_budget(&mut self) -> &MemoryBudget {
            &self.budget
        }
    }

    // A block that traps once the budget refused a growth fails the yield as
    // the budget's trap, the one the run ends with.
    // @behavior T-392
    #[test]
    fn a_block_trapping_after_a_refused_growth_fails_the_yield_as_the_budgets_trap() {
        let budget = MemoryBudget::new(Some(1 << 20));
        budget.arm(0);
        let _ = budget.charge_growth(2 << 20);
        let mut guest = TrapsAfterRefusal {
            calls: Calls::default(),
            budget,
        };
        guest.calls.reentry_trap = Some("unreachable".to_string());

        let trap = FrameYielder {
            guest: &mut guest,
            frame: 0,
        }
        .ending_trap("unused");

        assert!(
            matches!(trap, Trap::MemoryLimit(_)),
            "a yield whose block trapped after memory_limit refused a growth must fail as \
             the memory cap's trap, got {trap:?}"
        );
    }

    /// An instance whose downcall answers `answer` once, or serves no downcall
    /// when there is none.
    struct Answers {
        calls: Calls<String>,
        answer: Option<Result<Vec<u8>, DowncallError<String>>>,
    }

    impl GuestInstance for Answers {
        type Fault = String;

        fn calls(&mut self) -> &mut Calls<String> {
            &mut self.calls
        }

        fn downcall(&mut self, _request: &[u8]) -> Option<Result<Vec<u8>, DowncallError<String>>> {
            self.answer.take()
        }

        fn trap_of(&mut self, fault: &String) -> Trap {
            Trap::Other(fault.clone())
        }

        fn memory_budget(&mut self) -> &MemoryBudget {
            crate::endpoint::tests::unbounded_budget()
        }
    }

    /// The trap a yield to a block fails with when the downcall answers
    /// `answer`, and whether the guest's own trap was kept for the run.
    fn yield_failing_with(
        answer: Option<Result<Vec<u8>, DowncallError<String>>>,
    ) -> (String, bool) {
        yield_of_failing_with(b"", answer)
    }

    /// The trap a yield of `args` to a block fails with when the downcall
    /// answers `answer`, and whether the guest's own trap was kept for the
    /// run.
    fn yield_of_failing_with(
        args: &[u8],
        answer: Option<Result<Vec<u8>, DowncallError<String>>>,
    ) -> (String, bool) {
        crate::sched::testing::run_task(None, || {
            let mut guest = Answers {
                calls: Calls::default(),
                answer,
            };
            let reply = FrameYielder {
                guest: &mut guest,
                frame: 0,
            }
            .yield_to_block(DowncallMessage::yield_to(0, |message| {
                message.extend_from_slice(args)
            }));
            let trap = match reply {
                Err(trap) => trap.to_string(),
                Ok(_) => "answered".to_string(),
            };
            (trap, guest.calls.reentry_trap.is_some())
        })
    }

    // @behavior T-403
    #[test]
    fn a_yield_the_guest_was_never_sent_takes_no_number() {
        crate::sched::testing::run_task(None, || {
            let mut guest = Answers {
                calls: Calls::default(),
                answer: None,
            };
            let mut seq_of = |args: &[u8]| {
                guest.answer = Some(Ok(YieldReply::<OkMessage>::Break
                    .encode()
                    .unwrap_or_default()));
                let request =
                    DowncallMessage::yield_to(0, |message| message.extend_from_slice(args));
                FrameYielder {
                    guest: &mut guest,
                    frame: 0,
                }
                .yield_to_block(request)
                .ok()
                .map(|answer| answer.seq)
            };
            assert_eq!(
                [seq_of(b""), seq_of(&vec![0; MAX_MESSAGE_LEN]), seq_of(b""),],
                [Some(0), None, Some(1)],
                "a yield refused before the guest was sent it must leave the next one the number \
                 the guest counts it by"
            );
        });
    }

    #[test]
    fn a_guest_that_already_trapped_is_handed_nothing_more() {
        crate::sched::testing::run_task(None, || {
            let trap_message = || Some("unreachable".to_string());
            let mut guest = Answers {
                calls: Calls::default(),
                answer: Some(Ok(b"block answer".to_vec())),
            };
            guest.calls.reentry_trap = trap_message();
            let result = super::hand_preamble(&mut guest, b"setup");

            guest.calls.reentry_trap = trap_message();
            let yield_result = FrameYielder {
                guest: &mut guest,
                frame: 0,
            }
            .yield_to_block(DowncallMessage::yield_to(0, |_| ()))
            .map_err(|trap| trap.to_string());

            assert_eq!(
                (
                    matches!(result, Err(super::ImportEnd::Fault(_))),
                    yield_result.err(),
                    guest.answer.is_some(),
                ),
                (true, Some("unreachable".to_string()), true),
                "a guest that trapped during a callback must not be handed an import's answer or \
                 run for a block, and the invocation must end with its trap"
            );
        });
    }

    #[test]
    fn a_yield_whose_block_answers_nothing_readable_fails_naming_the_step() {
        let trap_message = || "unreachable".to_string();
        let failures = [
            yield_failing_with(None),
            yield_of_failing_with(&vec![0; MAX_MESSAGE_LEN], Some(Ok(b"never asked".to_vec()))),
            yield_failing_with(Some(Err(DowncallError::Trapped(trap_message())))),
            yield_failing_with(Some(Err(DowncallError::Unread(TooLarge)))),
            yield_failing_with(Some(Ok(Vec::new()))),
        ];
        let expected = [
            (super::INCOMPATIBLE_RUNTIME_MESSAGE, false),
            ("message exceeds the size limit", false),
            ("unreachable", true),
            ("block result message exceeds the size limit", false),
            ("the Sandbox returned an empty block result", false),
        ]
        .map(|(trap, kept)| (trap.to_string(), kept));
        assert_eq!(
            failures, expected,
            "a yield to a block whose downcall is missing, whose request is past the message cap, \
             that trapped while running, or that answered what the host cannot read must fail \
             naming that step, keeping the guest's own trap for the run"
        );
    }
}
