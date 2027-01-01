//! Guest dispatch proxy — the guest-side half of the dispatch pipeline.
//!
//! This module is the glue between a consuming guest crate's interpreter
//! bridge and the wasm-level `upcall` host import declared in
//! `crate::abi`. The Envelope's
//! Call and Reply layouts are the contract this module implements.
//!
//! `dispatch` sends a Call message around a payload it never reads as a
//! `call` upcall, and hands back the arm the Reply's tag named — the
//! ok body to the caller, the fault body or a break as an error. What either body means is the
//! payload codec's business, which is what lets a guest with its own
//! schema drive this layer with no MessagePack in its dependency graph.
//! On the host target a thread-local loopback hook stands in for
//! the `upcall` import so the demux logic tests without a real wasm
//! runtime.

use crate::abi::expect_message;
#[cfg(target_arch = "wasm32")]
use crate::abi::{take_list, upcall};
use kobako_transport::envelope::{self, CallMessage, CallReply, SpanEntry, SpanExit, Upcall};

/// Why a dispatch came back without a value.
///
/// Non-exhaustive: a guest matches on this, and a later way for the
/// exchange to fail should not break the ones already written. Keep a
/// wildcard arm and treat it the way `Envelope` is treated: the exchange
/// did not complete. `Unsupported` and `Break` are the exceptions: an
/// answer the caller may fall back from, and an exit the guest continues.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DispatchError {
    /// The host answered on the fault arm — the *normal* path for a
    /// Service raising an exception. Typed by the envelope, so a guest
    /// reads its own refusals whatever payload schema it speaks.
    Fault(envelope::Fault),
    /// A block exit unwound the Service; the guest that kept the exit
    /// continues it.
    Break,
    /// The exchange failed before a Reply could be framed: malformed
    /// bytes, an answer that is not a Reply envelope, or the host
    /// signalling `len == 0`.
    Envelope(envelope::DecodeError),
    /// The host does not serve the request.
    Unsupported(envelope::Unsupported),
}

impl From<envelope::DecodeError> for DispatchError {
    fn from(err: envelope::DecodeError) -> Self {
        DispatchError::Envelope(err)
    }
}

impl std::fmt::Display for DispatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DispatchError::Fault(_) => f.write_str("the Service answered on the fault arm"),
            DispatchError::Break => f.write_str("a block exit unwound the Service"),
            DispatchError::Envelope(err) => write!(f, "Sandbox communication error: {err}"),
            DispatchError::Unsupported(refusal) => {
                write!(
                    f,
                    "the host does not serve this request: {}",
                    refusal.message
                )
            }
        }
    }
}

impl std::error::Error for DispatchError {}

/// The bytes a Reply arrives in: inside a Guest Binary, the list the host
/// wrote into this instance; elsewhere, the loopback's answer.
#[cfg(target_arch = "wasm32")]
type ReplyBytes = crate::abi::HostList;
#[cfg(not(target_arch = "wasm32"))]
type ReplyBytes = Vec<u8>;

/// The value a Call came back with, still codec-encoded. It is read where
/// the Reply arrived, so a guest holds a large value once, and the Reply is
/// given back when this is dropped.
pub struct ReplyValue {
    reply: ReplyBytes,
    start: usize,
}

impl std::ops::Deref for ReplyValue {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.reply[self.start..]
    }
}

impl std::fmt::Debug for ReplyValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("ReplyValue").field(&&**self).finish()
    }
}

// ---------------------------------------------------------------------
// Full transport round-trip with loopback hook for host-target tests.
// ---------------------------------------------------------------------

/// Function signature for the host-target loopback. Receives the
/// *upcall bytes* the caller would have written into wasm linear
/// memory and returns the Reply bytes the host would have written
/// back through `cabi_realloc`. Pure in/out; no shared state.
#[cfg(all(test, not(target_arch = "wasm32")))]
type LoopbackFn = Box<dyn Fn(&[u8]) -> Vec<u8> + Send + 'static>;

#[cfg(all(test, not(target_arch = "wasm32")))]
thread_local! {
    static LOOPBACK: std::cell::RefCell<Option<LoopbackFn>> =
        const { std::cell::RefCell::new(None) };
}

/// Install a loopback hook for the current thread. Returns the previous
/// hook so test scaffolding can stack and restore. Test-only — the
/// loopback is the host-target stand-in for the wasm `upcall` import, exercised by this module's unit tests.
#[cfg(all(test, not(target_arch = "wasm32")))]
fn set_loopback(hook: Option<LoopbackFn>) -> Option<LoopbackFn> {
    LOOPBACK.with(|cell| std::mem::replace(&mut *cell.borrow_mut(), hook))
}

/// Route one Call to the host and answer with the body its Reply tagged.
///
/// The payload crosses untouched: the arm comes off the envelope's tag, so
/// the guest learns whether the Service returned or failed before any
/// schema reads a byte.
pub fn dispatch(message: CallMessage, block_given: bool) -> Result<ReplyValue, DispatchError> {
    let reply = host_call(&message.into_bytes(block_given))?;
    // The value is the Reply's tail, so it starts where the bytes before
    // it end.
    let start = match CallReply::decode(&reply)? {
        CallReply::Ok(value) => reply.len() - value.len(),
        CallReply::Fault(fault) => return Err(DispatchError::Fault(fault)),
        CallReply::Break => return Err(DispatchError::Break),
        CallReply::Unsupported(refusal) => return Err(DispatchError::Unsupported(refusal)),
    };
    Ok(ReplyValue { reply, start })
}

thread_local! {
    /// Whether the host serves span requests, until one answers that it
    /// does not. An instance runs one invocation, so a host is asked once
    /// per invocation.
    static SERVES_SPANS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Open a span of the guest's own named `label`, answering the id its exit
/// names. `None` when the host serves no spans, so the caller runs its
/// block unmarked. The answer is the same whether the run is recorded.
pub fn enter_span(label: &str) -> Option<u32> {
    if !SERVES_SPANS.get() {
        return None;
    }
    let reply = host_call(&expect_message(
        Upcall::SpanEntry(SpanEntry { label }).encode(),
    ))
    .ok()?;
    match CallReply::decode(&reply).ok()? {
        CallReply::Ok(body) => Some(u32::from_be_bytes(body.try_into().ok()?)),
        CallReply::Unsupported(_) => {
            SERVES_SPANS.set(false);
            None
        }
        _ => None,
    }
}

/// Close the span `exit` names. Its answer carries nothing, so a span the
/// host could not close leaves the guest as it was.
pub fn exit_span(exit: SpanExit<'_>) {
    let _ = host_call(&expect_message(Upcall::SpanExit(exit).encode()));
}

// ---------------------------------------------------------------------
// host_call — the only function that differs between wasm32 and host.
// ---------------------------------------------------------------------

#[cfg(target_arch = "wasm32")]
fn host_call(req_bytes: &[u8]) -> Result<crate::abi::HostList, DispatchError> {
    // On wasm32, pass the request by its current linear-memory address
    // and call the host import. The host reads `[req_ptr, req_ptr+len)`
    // out of our memory, writes the Reply into room it took from
    // `cabi_realloc`, and names it in the return area.
    //
    // The request bytes stay live for the synchronous upcall because
    // `req_bytes` is borrowed by this frame, which is parked on the wasm
    // stack until the host returns — no copy into a guest buffer is needed
    // on the request side.
    let req_ptr = req_bytes.as_ptr() as u32;
    let req_len = u32::try_from(req_bytes.len()).expect("a wasm32 length is a u32");
    let mut area = [0u32; 2];
    // SAFETY: the import reads `[req_ptr, req_ptr + req_len)`, which
    // `req_bytes` keeps live and unmoved for the whole call, and writes
    // the two u32 of `area`, which this frame owns.
    unsafe { upcall(req_ptr, req_len, area.as_mut_ptr() as u32) };
    // SAFETY: the host named the Reply it wrote into this instance.
    let reply = unsafe { take_list(area) };
    if reply.is_empty() {
        // An empty Reply frames no message, so it is refused rather than
        // decoded.
        return Err(DispatchError::Envelope(envelope::DecodeError::new(
            "the host returned an empty Reply",
        )));
    }
    Ok(reply)
}

/// Outside a Guest Binary there is no host to call.
#[cfg(all(not(test), not(target_arch = "wasm32")))]
fn host_call(_req_bytes: &[u8]) -> Result<Vec<u8>, DispatchError> {
    Err(DispatchError::Envelope(envelope::DecodeError::new(
        "a dispatch reaches a host only from inside a Guest Binary",
    )))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
fn host_call(req_bytes: &[u8]) -> Result<Vec<u8>, DispatchError> {
    LOOPBACK.with(|cell| match cell.borrow().as_ref() {
        Some(hook) => Ok(hook(req_bytes)),
        None => Err(DispatchError::Envelope(envelope::DecodeError::new(
            "no loopback hook installed; install one with set_loopback() \
             when calling dispatch on the host target",
        ))),
    })
}

// ---------------------------------------------------------------------
// Tests — fast tier (host target, always runs).
// ---------------------------------------------------------------------

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use kobako_transport::envelope::{Call, OkMessage, Target};

    /// Bytes standing in for a payload this layer must not interpret —
    /// deliberately not valid under any codec kobako ships.
    const OPAQUE: &[u8] = &[0xc1, 0x00, 0xff, 0x92];

    /// The message of a Call to `method` on `target` carrying `payload`.
    fn message(target: Target<'_>, method: &str, payload: &[u8]) -> CallMessage {
        CallMessage::new(target, method)
            .and_then(|call| {
                call.write(|mut message| {
                    message.extend_from_slice(payload);
                    Ok(message)
                })
            })
            .expect("a test's Call frames")
    }

    /// Helper: install a one-shot loopback that captures the request
    /// bytes and returns a canned Reply.
    fn install_canned(
        request_bytes: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
        reply_bytes: Vec<u8>,
    ) {
        let hook: LoopbackFn = Box::new(move |req: &[u8]| {
            request_bytes.lock().unwrap().extend_from_slice(req);
            reply_bytes.clone()
        });
        set_loopback(Some(hook));
    }

    fn clear_loopback() {
        set_loopback(None);
    }

    // @behavior T-176
    #[test]
    fn dispatch_returns_the_ok_body_uninterpreted() -> Result<(), envelope::EncodeError> {
        let request_bytes = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        install_canned(
            request_bytes.clone(),
            CallReply::Ok(OkMessage::from(OPAQUE)).encode()?,
        );

        let out = dispatch(
            message(Target::Path("MyService::Counter"), "value", OPAQUE),
            false,
        );
        clear_loopback();

        assert_eq!(
            out.as_deref(),
            Ok(OPAQUE),
            "a Reply on its ok arm through dispatch must hand back the body no schema read"
        );

        let expected = Upcall::Call(Call {
            target: Target::Path("MyService::Counter"),
            method: "value",
            block_given: false,
            payload: OPAQUE,
        })
        .encode()?;
        assert_eq!(
            *request_bytes.lock().unwrap(),
            expected,
            "the bytes dispatch writes must be a call upcall carrying the payload verbatim"
        );
        Ok(())
    }

    // @behavior T-177
    #[test]
    fn a_handle_target_rides_the_envelope_rather_than_the_payload()
    -> Result<(), envelope::EncodeError> {
        let request_bytes = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        install_canned(
            request_bytes.clone(),
            CallReply::Ok(OkMessage::from(&[][..])).encode()?,
        );

        let out = dispatch(message(Target::Handle(7), "commit", OPAQUE), false);
        clear_loopback();

        assert!(out.is_ok(), "a Handle-targeted call must reach the host");
        let message = request_bytes.lock().unwrap().clone();
        assert_eq!(
            message[0..6],
            [0x04, 1, 0, 0, 0, 7],
            "a Handle target must ride the envelope's kind tag and bare id after the call \
             tag, reachable without decoding the payload"
        );
        Ok(())
    }

    // @behavior T-178
    #[test]
    fn the_fault_arm_hands_back_its_body_for_the_caller_to_read()
    -> Result<(), envelope::EncodeError> {
        let request_bytes = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let fault = envelope::Fault::new(envelope::FaultKind::Undefined, "no such method");
        install_canned(request_bytes, CallReply::Fault(fault.clone()).encode()?);

        let out = dispatch(message(Target::Path("MyService::KV"), "get", &[]), false);
        clear_loopback();

        assert_eq!(
            out.err(),
            Some(DispatchError::Fault(fault)),
            "a Reply on its fault arm must surface the Fault the envelope typed, so a guest \
             reads a refusal without reaching a payload codec"
        );
        Ok(())
    }

    // @behavior T-179
    #[test]
    fn a_reply_the_envelope_cannot_frame_is_a_wire_fault() {
        let request_bytes = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        // A tag the envelope does not define, so the failure is caught
        // before any payload byte is read.
        install_canned(request_bytes, vec![0x7f]);

        let out = dispatch(message(Target::Path("G::M"), "x", &[]), false);
        clear_loopback();

        assert!(
            matches!(out, Err(DispatchError::Envelope(_))),
            "a tag the Reply envelope does not define must fail as a wire fault, got {out:?}"
        );
    }

    // @behavior OB-056
    #[test]
    fn a_host_serving_no_spans_is_asked_once() -> Result<(), envelope::EncodeError> {
        let request_bytes = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        install_canned(
            request_bytes.clone(),
            CallReply::Unsupported(envelope::Unsupported::new("no spans")).encode()?,
        );

        let answers = [enter_span("a"), enter_span("b")];
        clear_loopback();
        SERVES_SPANS.set(true);

        assert_eq!(
            answers,
            [None, None],
            "enter_span on a host answering unsupported must answer None, so the block runs unmarked"
        );
        assert_eq!(
            *request_bytes.lock().unwrap(),
            Upcall::SpanEntry(SpanEntry { label: "a" }).encode()?,
            "enter_span must send one span request to a host that answered unsupported, and \
             none after"
        );
        Ok(())
    }

    #[test]
    fn a_span_entry_answers_the_id_the_host_gave() -> Result<(), envelope::EncodeError> {
        let request_bytes = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        install_canned(
            request_bytes,
            CallReply::Ok(OkMessage::from(&7u32.to_be_bytes()[..])).encode()?,
        );

        let id = enter_span("parse");
        clear_loopback();

        assert_eq!(
            id,
            Some(7),
            "enter_span must answer the id the host's ok arm carried"
        );
        Ok(())
    }

    // @behavior T-180
    #[test]
    fn dispatch_without_loopback_fails_loudly() {
        // Defensive: if a test forgets to install a loopback, the
        // function must fail rather than block or panic.
        clear_loopback();
        let out = dispatch(message(Target::Path("G::M"), "x", &[]), false);
        match out {
            Err(DispatchError::Envelope(err)) => {
                let msg = err.message();
                assert!(msg.contains("loopback"), "unexpected message: {msg}");
            }
            other => panic!("expected a wire fault naming the missing loopback, got {other:?}"),
        }
    }
}
