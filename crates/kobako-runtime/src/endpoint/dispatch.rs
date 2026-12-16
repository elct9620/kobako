//! Host side of the `upcall` and `preamble` imports: hand the guest's Call
//! to the bound `DispatchHandler` and write its Reply back into guest
//! memory, or write the Invocation's Preamble there. A request under a tag
//! the host does not serve is answered as unsupported, so a guest asking
//! for a later operation can fall back.
//!
//! A failure lands on whoever is answerable for it, and always says why.
//! A trap the guest raises during a callback into it ends the invocation
//! as that trap. A Call the host could not answer is answered as an
//! internal failure naming why, and an answer too large for a message as
//! the service's own failure. Only an answer that cannot be written into
//! guest memory at all ends the invocation, as a trap naming why.

use std::sync::Arc;

use kobako_transport::envelope::{
    Call, CallReply, Downcall, Fault, FaultKind, Target, Unsupported, Upcall, YieldReply,
    SANDBOX_ERROR,
};

use super::buffer::{alloc_and_write, lower_list, oversized, read_buffer, within_cap, WriteError};
use super::instrument::Spans;
use super::invoke::read_answer;
use super::{GuestInstance, INCOMPATIBLE_RUNTIME_MESSAGE, NOT_KOBAKO_RUNTIME_MESSAGE};
use crate::dispatch::{unwritable_answer, Answer, DispatchHandler, Exception};
use crate::error::Trap;
use crate::sched::FatalSignal;
use crate::trace::{self, Key, Span, Value, ARGUMENTS, EXCEPTION, RESULT};
use crate::yielder::Yielder;
use crate::{sched, snapshot};

/// The state of the Calls open on one instance: who answers them, how many
/// stand open, and the first trap a callback into the guest raised, as the
/// guest counts the Calls it has open.
pub struct Calls<F> {
    on_dispatch: Option<Arc<dyn DispatchHandler>>,
    open: u32,
    reentry_trap: Option<F>,
    spans: Spans,
}

impl<F> Default for Calls<F> {
    fn default() -> Self {
        Self {
            on_dispatch: None,
            open: 0,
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
    /// The answer could not be written into guest memory, naming why.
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

    fn yield_to_block(&mut self, frame: u32, args: &[u8]) -> Result<YieldReply, Trap> {
        // A yield opens under its frame's `service:call`, the innermost span
        // open as the service yields.
        let content = trace::records_content();
        let arguments = content.then(|| trace::wire_field(ARGUMENTS, args));
        let span = Span::enter("service:yield", arguments.as_slice());
        // The block is the guest's own code, so the run runs again for it
        // inside the service's pause.
        // A block the guest trapped in fails the yield as the trap that
        // ends the run, so the service meets the cap that fired.
        let answered = sched::resume(|| drive_yield(self.guest, frame, args))
            .map_err(|msg| self.ending_trap(msg));
        let block_answered = answered.is_ok();
        let reply = answered.and_then(|ret| block_answer(self.guest, ret));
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
        reply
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

/// Answer one `upcall` with the Reply, named in the return area at `ret`,
/// or what ends the invocation instead.
pub fn handle<G: GuestInstance>(
    guest: &mut G,
    req_ptr: i32,
    req_len: i32,
    ret: i32,
) -> Result<(), ImportEnd<G::Fault>> {
    let reply = reply_to(guest, req_ptr, req_len)
        .or_else(|reason| {
            CallReply::Fault(Fault::new(FaultKind::Internal, reason))
                .encode()
                .map_err(oversized)
        })
        .map_err(ImportEnd::Unwritable)?;
    answer_import(guest, &reply, ret)
}

/// Answer one `preamble` call with `preamble`, the Invocation's Preamble
/// bytes, named in the return area at `ret`. Each call writes the same
/// bytes afresh, so the guest may ask as often as it likes.
pub fn hand_preamble<G: GuestInstance>(
    guest: &mut G,
    preamble: &[u8],
    ret: i32,
) -> Result<(), ImportEnd<G::Fault>> {
    answer_import(guest, preamble, ret)
}

/// Name `answer` in the return area at `ret`, or end the invocation: a trap
/// a callback raised comes first, then a run that is to stop, then an answer
/// that could not be written.
fn answer_import<G: GuestInstance>(
    guest: &mut G,
    answer: &[u8],
    ret: i32,
) -> Result<(), ImportEnd<G::Fault>> {
    let outcome = lower_from_callback(guest, answer, ret.cast_unsigned());
    if let Some(trap) = guest.calls().reentry_trap.take() {
        return Err(ImportEnd::Fault(trap));
    }
    if let Some(signal) = guest.calls().syscall_exit_to_user_mode() {
        return Err(ImportEnd::Stopped(signal));
    }
    outcome.map_err(ImportEnd::Unwritable)
}

/// The bytes of a service's `reply`, held to the message cap. An answer past
/// it is the service's to change, as any other answer the host cannot write
/// is: the service's call fails with why.
fn reply_bytes(reply: &CallReply) -> Result<Vec<u8>, Fault> {
    reply
        .encode()
        .map_err(oversized)
        .and_then(within_cap)
        .map_err(unwritable_answer)
}

/// The encoded reply to the guest's request.
fn reply_to<G: GuestInstance>(
    guest: &mut G,
    req_ptr: i32,
    req_len: i32,
) -> Result<Vec<u8>, String> {
    let req_bytes = read_request(guest, req_ptr, req_len)?;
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
                .map_err(oversized)?);
        }
        Ok(Upcall::SpanExit(exit)) => {
            let calls = guest.calls();
            return Ok(calls
                .spans
                .exit(calls.open, &exit)
                .encode()
                .map_err(oversized)?);
        }
        Ok(_) => {
            let refusal = Unsupported::new("the host does not serve this request");
            return Ok(CallReply::Unsupported(refusal)
                .encode()
                .map_err(oversized)?);
        }
        Err(_) => {
            return Err(
                "the guest sent a malformed Call envelope — please report this as a kobako bug"
                    .to_string(),
            )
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
        Ok(Answer { reply, exception }) => match reply_bytes(&reply) {
            Ok(bytes) => {
                if let (true, CallReply::Ok(value)) = (content, &reply) {
                    result = Some(trace::wire_field(RESULT, value));
                }
                (Ok(bytes), exception)
            }
            Err(fault) => {
                let failure = Exception::new(SANDBOX_ERROR, fault.message.as_str());
                (
                    CallReply::Fault(fault)
                        .encode()
                        .map_err(|err| oversized(err).to_owned()),
                    Some(failure),
                )
            }
        },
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

/// The request the guest hands the upcall import. Its `(ptr, len)` are
/// guest addresses, so they are read unsigned.
fn read_request<G: GuestInstance>(
    guest: &mut G,
    req_ptr: i32,
    req_len: i32,
) -> Result<Vec<u8>, String> {
    let memory = guest.memory().ok_or(NOT_KOBAKO_RUNTIME_MESSAGE)?;
    read_buffer(
        memory,
        req_ptr.cast_unsigned() as usize,
        req_len.cast_unsigned() as usize,
    )
    .map_err(|err| err.reason("request"))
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

/// Write `bytes` into the guest from inside a callback, answering where and
/// how long. A guest that has already trapped is not called again.
fn write_from_callback<G: GuestInstance>(
    guest: &mut G,
    bytes: &[u8],
) -> Result<(u32, u32), &'static str> {
    refuse_after_trap(guest)?;
    alloc_and_write(guest, bytes).map_err(|err| keep_write_failure(guest, err))
}

/// Write `bytes` into the guest from inside a callback and name them in the
/// return area at `ret`, as a host import answers a list.
fn lower_from_callback<G: GuestInstance>(
    guest: &mut G,
    bytes: &[u8],
    ret: u32,
) -> Result<(), &'static str> {
    refuse_after_trap(guest)?;
    lower_list(guest, bytes, ret).map_err(|err| keep_write_failure(guest, err))
}

fn refuse_after_trap<G: GuestInstance>(guest: &mut G) -> Result<(), &'static str> {
    match guest.calls().reentry_trap {
        Some(_) => Err("the Sandbox already trapped during this invocation"),
        None => Ok(()),
    }
}

/// Keep a trap a failed write raised, as `keep_trap` does, and answer why
/// the write failed.
fn keep_write_failure<G: GuestInstance>(guest: &mut G, err: WriteError<G::Fault>) -> &'static str {
    match err {
        WriteError::Refused(message) => message,
        WriteError::Trapped(trap) => keep_trap(
            guest,
            trap,
            "the Sandbox trapped while allocating memory for the request",
        ),
        WriteError::OutOfBounds => "could not write the request into the Sandbox's memory",
    }
}

/// Run the guest's block for the yield of `frame`, answering where its
/// answer lies.
fn drive_yield<G: GuestInstance>(
    guest: &mut G,
    frame: u32,
    args: &[u8],
) -> Result<u32, &'static str> {
    let request = Downcall::Yield {
        frame,
        args: args.to_vec(),
    }
    .encode()
    .map_err(oversized)?;
    let (req_ptr, req_len) = write_from_callback(guest, &request)?;
    guest
        .downcall(req_ptr.cast_signed(), req_len.cast_signed())
        .ok_or(INCOMPATIBLE_RUNTIME_MESSAGE)?
        .map_err(|trap| keep_trap(guest, trap, "the Sandbox trapped while invoking a block"))
}

/// The answer the guest's block left at `ret`, or the trap of an answer the
/// host cannot read.
fn block_answer<G: GuestInstance>(guest: &mut G, ret: u32) -> Result<YieldReply, Trap> {
    let reply = read_answer(guest, ret, "block result")?;
    if reply.is_empty() {
        return Err(Trap::Other(
            "the Sandbox returned an empty block result".to_string(),
        ));
    }
    YieldReply::decode(&reply).map_err(|err| Trap::Other(err.to_string()))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{Calls, FrameYielder};
    use crate::endpoint::GuestInstance;
    use crate::error::Trap;
    use crate::memcg::MemoryBudget;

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

        fn memory(&mut self) -> Option<&mut [u8]> {
            None
        }

        fn realloc(&mut self, _: u32, _: u32, _: u32, _: u32) -> Option<Result<u32, String>> {
            None
        }

        fn downcall(&mut self, _ptr: i32, _len: i32) -> Option<Result<u32, String>> {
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
}
