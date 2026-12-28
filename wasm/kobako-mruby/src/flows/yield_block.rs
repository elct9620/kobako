//! The `yield` downcall — host-initiated re-entry into a guest block.
//!
//! The host sends it from inside an upcall it is still answering when
//! a Service method invokes its Yielder. The flow answers with a value;
//! `export_guest!` frames it into a buffer the host reads.
//!
//! ## Body
//!
//! 1. Resolve the active `mrb_state` via the module-level `MRB` slot and
//!    read the block of the open Call the request names off `BLOCK_STACK`.
//! 2. Read the yield arguments out of the request buffer through the
//!    guest's payload codec, which needs that VM to build values.
//! 3. Yield to the block through beni's protected `Proc::call` so any
//!    guest-side raise (or `break` / Proc-`return` RBreak) lands as `Err`
//!    instead of long-jumping past the Rust frame.
//! 4. Answer with the outcome as a Yield Reply:
//!     * normal return of a representable value → the ok arm carrying the
//!       value as a codec-encoded payload
//!     * a `break` or a Proc `return` leaving the block → the bare break
//!       arm, the exit held until the Service it unwinds answers
//!     * a raised exception, or a return value the codec has no
//!       representation for → the error arm carrying an Error Record

use kobako_transport::envelope::{ErrorRecord, OkMessage, YieldReply};

use crate::codec::{CodecError, PayloadCodec};
use crate::refusal::Position;
use crate::runtime::Kobako;

pub(crate) fn yield_to_block<G: crate::MrbGuest>(frame: u32, args: &[u8]) -> YieldReply<OkMessage> {
    use super::mrb_slot::MRB;
    use crate::runtime::block_exit::BLOCK_RAISES;
    use crate::runtime::block_stack::BLOCK_STACK;

    // Counted before anything can fail, as the host counted it on sending.
    let seq = BLOCK_RAISES.count_yield();

    // Resolve the active VM + Kobako runtime + bound block. The
    // codec needs the VM to build values, so the buffer is read after it.
    let Some(mrb) = MRB.as_ref() else {
        return error_reply(
            "RuntimeError",
            "block was called outside an active Sandbox invocation",
            Vec::new(),
        );
    };
    // SAFETY: MRB is `Some` only after `Kobako::init` ran for the
    // current invocation, satisfying `from_mrb_unchecked`'s precondition; the
    // active VM behind `mrb` outlives the returned token.
    let kobako = unsafe { Kobako::from_mrb_unchecked(mrb) };
    // Only bytes leave this yield, and an exit it holds is rooted, so what
    // it allocated is the collector's again. The Call it runs in would
    // otherwise keep every yield's garbage until its Service returned.
    let _scope = mrb.arena_scope();
    let Some(block) = BLOCK_STACK.get(frame) else {
        return error_reply("LocalJumpError", "no block given (yield)", Vec::new());
    };

    // Read the yield arguments through the guest's codec. One it
    // cannot read fails the round-trip rather than reaching the block.
    let args = match G::Codec::decode_yield_arguments(&kobako, args) {
        Ok(args) => args,
        Err(err) => return codec_reply(mrb, &kobako, seq, Position::YieldArguments, err),
    };

    // Protected yield via beni's `Proc::call`, which folds the
    // `mrb_yield_argv` + protect machinery — a guest-side raise / break /
    // Proc-`return` surfaces as `Err` instead of long-jumping past the
    // Rust frame.
    let result = kobako.call_guest(|mrb| block.call(mrb, args.as_slice()));

    // Classify the outcome. Hold any exit object immediately on
    // the Err path, before any other mruby allocation could sweep it out
    // of the GC arena.
    match result {
        Ok(value) => value_reply::<G>(mrb, &kobako, seq, value),
        Err(raised) => raised_reply(mrb, &kobako, seq, &raised),
    }
}

fn raised_reply(
    mrb: &'static beni::Mrb,
    kobako: &Kobako,
    seq: u32,
    raised: &beni::Error,
) -> YieldReply<OkMessage> {
    match raised {
        beni::Error::Exception(exc) => exit_reply(mrb, kobako, seq, *exc),
        // Neither calling a block nor reading a value compiles anything, so
        // no parse failure reaches here, and a Rust panic inside a protected
        // call surfaces only under unwinding panics — the guest builds with
        // `panic = "abort"`. Neither arm is reachable in production.
        beni::Error::Syntax(_) | beni::Error::Panic(_) => std::process::abort(),
    }
}

/// What the codec could not carry at `position` reaches the Service's yield
/// site, one mruby raised held as a block's own raise is.
fn codec_reply(
    mrb: &'static beni::Mrb,
    kobako: &Kobako,
    seq: u32,
    position: Position,
    err: CodecError,
) -> YieldReply<OkMessage> {
    match crate::refusal::at(position, err) {
        Ok(refusal) => error_reply(refusal.class, &refusal.message, Vec::new()),
        Err(raised) => raised_reply(mrb, kobako, seq, &raised),
    }
}

/// mruby already raises `E_LOCALJUMP_ERROR` for the orphan-block and
/// orphan-Proc shapes, so an RBreak here is a `break` or a Proc `return`
/// whose target is still on the guest stack, past this yield. The guest
/// keeps it and the Service only unwinds; the exit continues when that
/// Service's Call answers.
fn exit_reply(
    mrb: &'static beni::Mrb,
    kobako: &Kobako,
    seq: u32,
    exc: beni::Value,
) -> YieldReply<OkMessage> {
    use beni::ReprValue;
    if exc.as_break().is_none() {
        return exception_reply(mrb, kobako, seq, exc);
    }
    crate::runtime::block_exit::BLOCK_EXIT.set(mrb, exc);
    YieldReply::Break
}

/// A value the schema cannot write surfaces as an error arm the host
/// Yielder reifies at the Service's yield site, rather than being coerced
/// to a String.
fn value_reply<G: crate::MrbGuest>(
    mrb: &'static beni::Mrb,
    kobako: &Kobako,
    seq: u32,
    value: beni::Value,
) -> YieldReply<OkMessage> {
    match OkMessage::write(|message| G::Codec::encode_value(kobako, value, message)) {
        Ok(message) => YieldReply::Ok(message),
        Err(err) => codec_reply(mrb, kobako, seq, Position::BlockReturnValue, err),
    }
}

fn exception_reply(
    mrb: &'static beni::Mrb,
    kobako: &Kobako,
    seq: u32,
    exc: beni::Value,
) -> YieldReply<OkMessage> {
    let (class, message, backtrace) = super::panic::exception_fields(kobako, exc);
    // Held past the round-trip: the Service may rescue this, and once it
    // lets it go, its dispatch re-raises this very object rather than a
    // class and message rebuilt from the wire.
    crate::runtime::block_exit::BLOCK_RAISES.hold(mrb, seq, exc);
    error_reply(&class, &message, backtrace)
}

fn error_reply(class: &str, message: &str, backtrace: Vec<String>) -> YieldReply<OkMessage> {
    YieldReply::Error(ErrorRecord {
        name: class.into(),
        message: message.into(),
        backtrace,
    })
}
